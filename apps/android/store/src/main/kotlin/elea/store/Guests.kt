package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.putJsonArray
import okhttp3.Request
import java.util.UUID

/** The most files the server lists in one answer, and those it decides about at once. */
private const val AT_ONCE = 500

private const val GUEST_FILES = "api/guest-files"

/** How much of what guests sent there is for the user to decide about. */
@Serializable
public data class GuestSummary(
    /** Whether an admin lets links to albums take files of guests. */
    val enabled: Boolean,
    val waiting: Int,
    /** Those that can still be taken back. */
    val refused: Int,
)

/** Which files of guests to show. */
public enum class GuestFilter(
    /** As the server calls it. */
    internal val key: String,
) {
    WAITING("waiting"),
    REFUSED("refused"),
}

/** How far the server is with a file of a guest. */
@Serializable
public enum class GuestFileState {
    /** It has not looked into it yet. */
    @SerialName("checking")
    CHECKING,

    @SerialName("ready")
    READY,

    /** It is damaged or not what it claims to be, and can only be refused. */
    @SerialName("unreadable")
    UNREADABLE,
}

/** A photo or video of the user's that a guest sent as well. */
@Serializable
public data class GuestDuplicate(
    /** The same file, as opposed to one that looks the same. */
    val exact: Boolean,
    val trashed: Boolean,
)

/** What one guest sent in one go. */
public data class GuestBatch(
    val id: String,
    /** What the guest calls themselves, which can be anything. */
    val guest: String,
    /** Milliseconds since 1970. */
    val sentAt: Long,
    /** The name of the album the files go to; null when it is gone, and they only go to the library. */
    val album: String?,
    /** The user's note on the link it came through. */
    val link: String?,
)

/** A photo or video of a guest, of which the phone only ever gets the pictures the server makes: it is a stranger's. */
public class GuestFile(
    public val id: String,
    public val batch: GuestBatch,
    public val state: GuestFileState,
    public val isVideo: Boolean,
    /** Width over height as displayed; null until the server looked into it. */
    public val ratio: Float?,
    public val durationMs: Long?,
    public val thumbhash: ByteArray?,
    /** When the server deletes it unless the user decides otherwise, in milliseconds since 1970. */
    public val deletedAt: Long,
    public val isRefused: Boolean,
    /** What the user has already. */
    public val duplicate: GuestDuplicate?,
) {
    /** Tells it apart in a [Timeline]. */
    public val key: Long = UUID.fromString(id).leastSignificantBits
}

/** The files of guests as the server told them last. */
public class GuestList(
    /** By batch, the latest batch first; null before the server told. */
    public val files: List<GuestFile>? = null,
    /** Whether nothing says that the server has others by now. Only then there is something to decide about. */
    public val isCurrent: Boolean = false,
    /** Why the server did not tell when it was asked last. */
    public val failure: ApiException? = null,
)

/** These files in their order, for what shows the photos of a timeline. */
public fun List<GuestFile>.timeline(): Timeline {
    val hashes = map { it.thumbhash ?: ByteArray(0) }
    val ends = hashes.runningFold(0) { end, hash -> end + hash.size }
    val packed = ByteArray(ends.last())
    hashes.forEachIndexed { index, hash -> hash.copyInto(packed, ends[index]) }
    return Timeline(
        keys = LongArray(size) { this[it].key },
        takenAt = LongArray(size) { this[it].batch.sentAt },
        ratios = FloatArray(size) { this[it].ratio ?: 1f },
        flags = ByteArray(size) { (if (this[it].isVideo) Timeline.VIDEO else 0).toByte() },
        durations = IntArray(size) { this[it].durationMs?.toInt() ?: -1 },
        thumbhashes = packed,
        thumbhashEnds = ends.drop(1).toIntArray(),
        photos = IntArray(size) { 1 },
        months = emptyList(),
        ranks = IntArray(size) { it },
    )
}

@Serializable
private class GuestPage(
    val files: List<File>,
    val batches: List<Batch>,
    val hasMore: Boolean,
) {
    @Serializable
    class File(
        val id: String,
        val batchId: String,
        val state: GuestFileState,
        @Serializable(InstantText::class) val refusedAt: Long? = null,
        @Serializable(InstantText::class) val deletedAt: Long,
        @Serializable(KindText::class) val kind: Kind? = null,
        val width: Int? = null,
        val height: Int? = null,
        val durationMs: Long? = null,
        @Serializable(Base64Text::class) val thumbhash: ByteArray? = null,
        val duplicate: GuestDuplicate? = null,
    )

    @Serializable
    class Batch(
        val id: String,
        val guestName: String,
        @Serializable(InstantText::class) val createdAt: Long,
        val album: Album? = null,
        val linkLabel: String? = null,
    )

    @Serializable
    class Album(
        val name: String,
    )
}

internal suspend fun ApiClient.guestSummary(): GuestSummary = get(GUEST_FILES, mapOf("limit" to "1"))

/** All of them, each once: a decision made meanwhile moves others up into the page before. */
private suspend fun ApiClient.guestFiles(filter: GuestFilter): List<GuestFile> {
    val files = LinkedHashMap<String, GuestFile>()
    var offset = 0
    while (true) {
        val page: GuestPage =
            get(GUEST_FILES, mapOf("show" to filter.key, "offset" to "$offset", "limit" to "$AT_ONCE"))
        val batches =
            page.batches.associate {
                it.id to GuestBatch(it.id, it.guestName, it.createdAt, it.album?.name, it.linkLabel)
            }
        for (file in page.files) {
            val batch = batches[file.batchId] ?: continue
            files.putIfAbsent(file.id, file.of(batch))
        }
        if (!page.hasMore || page.files.isEmpty()) return files.values.toList()
        offset += AT_ONCE
    }
}

private fun GuestPage.File.of(batch: GuestBatch) =
    GuestFile(
        id = id,
        batch = batch,
        state = state,
        isVideo = kind == Kind.VIDEO,
        ratio = if (width == null || height == null || width <= 0 || height <= 0) null else width / height.toFloat(),
        durationMs = durationMs,
        thumbhash = thumbhash,
        deletedAt = deletedAt,
        isRefused = refusedAt != null,
        duplicate = duplicate,
    )

/**
 * What guests sent through links to the user's albums, until the user decided about it. All of it needs the server, and
 * nothing of it is ever written to the phone.
 */
public class Guests internal constructor(
    private val api: ApiClient,
    private val requests: Requests,
    /** Counts the syncs, one of which follows whenever something about these files changed on the server. */
    private val synced: StateFlow<Long>,
) {
    private val mutableSummary = MutableStateFlow<GuestSummary?>(null)
    private val lists = GuestFilter.entries.associateWith { MutableStateFlow(GuestList()) }

    /** Counts the decisions, which a list that was asked for before does not know. */
    private var decisions = 0

    /** Null before the server told. */
    public val summary: StateFlow<GuestSummary?> = mutableSummary.asStateFlow()

    public fun list(filter: GuestFilter): StateFlow<GuestList> = lists.getValue(filter).asStateFlow()

    /** Asks how much there is, with every sync. A server that does not know what guests are has nothing of them. */
    internal suspend fun count() {
        try {
            mutableSummary.value = api.guestSummary()
        } catch (e: ApiException) {
            if (e is ApiException.Unreachable || (e is ApiException.Refused && e.code == "unauthenticated")) throw e
        }
    }

    /** Keeps the [list] as the server has it, for as long as it runs. */
    public suspend fun follow(filter: GuestFilter): Nothing = synced.collect { load(filter) }

    /** Asks for the [list], which says how that went. */
    public suspend fun load(filter: GuestFilter) {
        while (true) {
            val began = synchronized(this) { decisions }
            val files =
                try {
                    requests.answered { api.guestFiles(filter) }
                } catch (e: ApiException) {
                    lists.getValue(filter).update { GuestList(it.files, isCurrent = false, e) }
                    return
                }
            if (keep(filter, files, began)) return
        }
    }

    /** Whether the [files] are still what the server has, which they are not when the user decided since it [began]. */
    private fun keep(
        filter: GuestFilter,
        files: List<GuestFile>,
        began: Int,
    ): Boolean =
        synchronized(this) {
            if (began != decisions) return false
            lists.getValue(filter).value = GuestList(files, isCurrent = true)
            return true
        }

    /**
     * Takes the files with these [ids] into the user's library and the albums they were sent to; all of them have to be
     * [GuestFileState.READY]. Fails with an [ApiException], as all that follows. Then the list was asked for again, as
     * the server may have done it all the same.
     */
    public suspend fun accept(ids: List<String>): Unit =
        decide(ids, GuestFilter.WAITING) { api.send<JsonObject, JsonObject>("POST", "$GUEST_FILES/accept", it) }

    /** Puts them where they can be taken back for a few days. */
    public suspend fun refuse(ids: List<String>): Unit =
        decide(ids, GuestFilter.WAITING) { api.tell("POST", "$GUEST_FILES/refuse", it) }

    /** Lets refused ones wait for a decision again. */
    public suspend fun restore(ids: List<String>): Unit =
        decide(ids, GuestFilter.REFUSED) { api.tell("POST", "$GUEST_FILES/restore", it) }

    /** Deletes refused ones for good. */
    public suspend fun delete(ids: List<String>): Unit =
        decide(ids, GuestFilter.REFUSED) { api.tell("POST", "$GUEST_FILES/delete", it) }

    private suspend fun decide(
        ids: List<String>,
        from: GuestFilter,
        send: suspend (JsonObject) -> Unit,
    ) {
        try {
            for (some in ids.chunked(AT_ONCE)) {
                requests.answered { send(buildJsonObject { putJsonArray("fileIds") { some.forEach(::add) } }) }
                val gone = some.toSet()
                decided(from) { GuestList(files?.filterNot { it.id in gone }, isCurrent, failure) }
            }
        } catch (e: ApiException) {
            // Whether it was done nobody can tell from here.
            decided(from) { GuestList(files, isCurrent = false, failure) }
            load(from)
            throw e
        } finally {
            // For what came into the library, the notices and the other list.
            requests.scope.launch { requests.refresh() }
        }
    }

    /** Says what came of a decision, which no answer to an earlier question knows. */
    private fun decided(
        from: GuestFilter,
        change: GuestList.() -> GuestList,
    ): Unit =
        synchronized(this) {
            decisions += 1
            lists.getValue(from).update(change)
        }

    /** The JPEG of at most 512 pixels that the server made of a file; null when there is none. */
    public suspend fun thumbnail(id: String): ByteArray? = picture(id, "thumbnail")

    /** The JPEG of at most 2048 pixels that the server made of a file, or of a frame of it; null when there is none. */
    public suspend fun preview(id: String): ByteArray? = picture(id, "preview")

    private suspend fun picture(
        id: String,
        rendition: String,
    ): ByteArray? =
        try {
            val request = Request.Builder().url(api.url("$GUEST_FILES/$id/$rendition")).build()
            requests.answered { api.exchange(request) { it.body.bytes() } }
        } catch (e: ApiException.Refused) {
            if (e.status == 404) null else throw e
        }
}
