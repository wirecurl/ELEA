package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import okhttp3.Call
import okhttp3.Request
import java.util.UUID
import kotlin.coroutines.cancellation.CancellationException

private const val AREA = "api/hidden"

/** The most the server lists in one answer. */
private const val AT_ONCE = 500

/** What the server says as long as nobody has shown that it is the user who asks. */
private const val CLOSED = "confirmation_required"

/** A photo or video the user hides. */
public class HiddenPhoto(
    public val id: String,
    public val isVideo: Boolean,
    /** Whether it is a photo with motion. */
    public val isLive: Boolean,
    public val isRaw: Boolean,
    /** Width over height as displayed. */
    public val ratio: Float,
    /** The wall clock where it was taken, or when it arrived if that is unknown, in milliseconds as if it were UTC. */
    public val takenAt: Long,
    public val durationMs: Long?,
    public val thumbhash: ByteArray?,
    /** Whether it is in the shared library, where the other members see it. */
    public val isShared: Boolean,
    /** Whether somebody else brought it there, who alone can delete it for good. */
    public val isForeign: Boolean,
    /** Null unless it is in the trash. */
    public val expiry: Expiry?,
) {
    /** Tells it apart in a [Timeline]. */
    public val key: Long = UUID.fromString(id).leastSignificantBits
}

/** These photos in their order, which is that of a timeline, for what shows one. */
public fun List<HiddenPhoto>.timeline(): Timeline {
    val rows = TimelineRows(size)
    forEach { photo ->
        rows.add(
            key = photo.key,
            takenAt = photo.takenAt,
            placedAt = photo.takenAt,
            ratio = photo.ratio,
            flags =
                listOf(
                    Timeline.VIDEO to photo.isVideo,
                    Timeline.LIVE to photo.isLive,
                    Timeline.RAW to photo.isRaw,
                    Timeline.SHARED to photo.isShared,
                    Timeline.FOREIGN to photo.isForeign,
                ).sumOf { (flag, isSet) -> if (isSet) flag else 0 },
            durationMs = photo.durationMs?.coerceAtMost(Int.MAX_VALUE.toLong())?.toInt() ?: -1,
            thumbhash = photo.thumbhash,
            place = -1,
            photos = 1,
        )
    }
    return rows.timeline(emptyMap(), oldestFirst = false, expiries = map { it.expiry })
}

@Serializable
private class HiddenPage(
    val assets: List<Hidden>,
    val hasMore: Boolean,
) {
    @Serializable
    class Hidden(
        val asset: Asset,
        @Serializable(InstantText::class) val createdAt: Long,
        val trash: Trash? = null,
    )

    @Serializable
    class Asset(
        val id: String,
        val libraryId: String,
        val contributorId: String,
        @Serializable(KindText::class) val kind: Kind,
        val aspectRatio: Float,
        val capture: SyncPage.Capture? = null,
        val durationMs: Long? = null,
        @Serializable(Base64Text::class) val thumbhash: ByteArray? = null,
        val livePhoto: Boolean,
        val raw: Boolean,
    )

    @Serializable
    class Trash(
        val trashedBy: SyncPage.User,
        @Serializable(InstantText::class) val expiresAt: Long,
    )
}

@Serializable
private class HiddenKey(
    val key: String,
)

/**
 * What the user hides, which only the server tells and only after the user has shown that it is them. All of it needs the
 * server, and nothing of it is ever written to the phone. Everything that asks fails with an [ApiException].
 */
public class HiddenArea internal constructor(
    private val api: ApiClient,
    private val requests: Requests,
    private val user: String,
    /** The id of the user's own library; null before the first sync. */
    private val personal: suspend () -> String?,
) {
    public sealed interface State {
        public data object Closed : State

        public class Open(
            /** The newest first; null before the server told. */
            public val photos: List<HiddenPhoto>? = null,
            /** Why the server did not tell when it was asked last. */
            public val failure: ApiException? = null,
        ) : State
    }

    private val mutableState = MutableStateFlow<State>(State.Closed)
    public val state: StateFlow<State> = mutableState.asStateFlow()

    /** Counts what makes an answer that is still on its way out of date: opening, closing, and every change. */
    private var turns = 0
    private var openings = 0

    /** The server is being told that it is closed, which must not come after it was opened again. */
    private var closing: Job? = null

    /** Opens it with the [password] of the user's account. */
    public suspend fun openWithPassword(password: String): Unit =
        open {
            api.tell(
                "POST",
                "api/me/confirmation",
                buildJsonObject {
                    put("password", password)
                    put("purpose", "hidden")
                },
            )
        }

    /** Opens it with the last key that [newKey] gave this phone. */
    public suspend fun openWithKey(key: String): Unit = open { api.tell("POST", "$AREA/key", HiddenKey(key)) }

    private suspend fun open(confirm: suspend () -> Unit) {
        closing?.join()
        try {
            requests.answered(confirm)
        } catch (e: CancellationException) {
            // Nobody waits for it any more, but the server may have opened it.
            tellClosed()
            throw e
        }
        synchronized(this) {
            turns += 1
            openings += 1
            mutableState.value = State.Open()
        }
    }

    /** A key that opens it from now on, in place of the one this phone had. To be asked for while it is open. */
    public suspend fun newKey(): String = inside { api.send<JsonObject, HiddenKey>("PUT", "$AREA/key", NOTHING).key }

    /** Has the server forget the key of this phone. */
    public suspend fun forgetKey(): Unit = requests.answered { api.send("DELETE", "$AREA/key") }

    /** Forgets what the server told at once, and has it tell nothing more. Out of reach it closes by itself. */
    public fun close() {
        if (forget()) tellClosed()
    }

    private fun tellClosed() {
        closing =
            requests.scope.launch {
                try {
                    requests.answered { api.send("DELETE", "$AREA/open") }
                } catch (_: ApiException) {
                    // It does so a few minutes after it was asked last.
                }
            }
    }

    /** Whether there was something to forget. */
    private fun forget(): Boolean =
        synchronized(this) {
            turns += 1
            val wasOpen = mutableState.value is State.Open
            mutableState.value = State.Closed
            wasOpen
        }

    /** What [ask] gets, noticing when the server has closed it by itself. */
    private suspend fun <T> inside(ask: suspend () -> T): T {
        val began = synchronized(this) { openings }
        try {
            return requests.answered(ask)
        } catch (e: ApiException.Refused) {
            synchronized(this) { if (e.code == CLOSED && began == openings) forget() }
            throw e
        }
    }

    /** Asks for all there is; [state] says how that went. */
    public suspend fun load() {
        while (true) {
            val began = synchronized(this) { turns.takeIf { mutableState.value is State.Open } } ?: return
            val open =
                try {
                    State.Open(photos(personal()))
                } catch (e: ApiException) {
                    State.Open((state.value as? State.Open)?.photos, e)
                }
            synchronized(this) {
                if (began == turns) {
                    mutableState.value = open
                    return
                }
            }
        }
    }

    /** All of them, each once: what was hidden meanwhile moves others down into the page after. */
    private suspend fun photos(personal: String?): List<HiddenPhoto> {
        val photos = LinkedHashMap<String, HiddenPhoto>()
        var offset = 0
        while (true) {
            val query = mapOf("offset" to "$offset", "limit" to "$AT_ONCE")
            val page: HiddenPage = inside { api.get("$AREA/assets", query) }
            page.assets.forEach { photos.putIfAbsent(it.asset.id, it.photo(personal)) }
            if (!page.hasMore || page.assets.isEmpty()) return photos.values.toList()
            offset += AT_ONCE
        }
    }

    private fun HiddenPage.Hidden.photo(personal: String?) =
        HiddenPhoto(
            id = asset.id,
            isVideo = asset.kind == Kind.VIDEO,
            isLive = asset.livePhoto,
            isRaw = asset.raw,
            ratio = asset.aspectRatio,
            takenAt = asset.capture?.local ?: createdAt,
            durationMs = asset.durationMs,
            thumbhash = asset.thumbhash,
            isShared = asset.libraryId != personal,
            isForeign = asset.libraryId != personal && asset.contributorId != user,
            expiry = trash?.let { Expiry(it.expiresAt, by = if (it.trashedBy.id == user) null else it.trashedBy.name) },
        )

    /** Keeps it open on the server while somebody is there and nothing else is asked for. */
    public suspend fun keepOpen() {
        inside { api.get<HiddenPage>("$AREA/assets", mapOf("limit" to "1")) }
    }

    /** Shows the photos with these [ids] where they were, with the rest of their stacks and what has the same file. */
    public suspend fun unhide(ids: List<String>): Unit = change("unhide", ids)

    /** Puts them into the trash, of the shared library for everybody. They stay hidden. */
    public suspend fun trash(ids: List<String>): Unit = change("trash", ids)

    /** Takes them out of the trash. They stay hidden. */
    public suspend fun restore(ids: List<String>): Unit = change("restore", ids)

    /** Deletes them for good, which have to be in the trash. */
    public suspend fun delete(ids: List<String>): Unit = change("delete", ids)

    private suspend fun change(
        what: String,
        ids: List<String>,
    ) {
        try {
            for (some in ids.chunked(MAX_COMMAND_ASSETS)) {
                inside {
                    api.tell(
                        "POST",
                        "$AREA/assets/$what",
                        buildJsonObject { putJsonArray("assetIds") { some.forEach(::add) } },
                    )
                }
            }
        } finally {
            // Also after a failure nobody can tell from here what was done.
            synchronized(this) { turns += 1 }
            requests.scope.launch { requests.refresh() }
        }
        load()
    }

    /** The JPEG of at most 512 pixels that the server made; null when there is none. */
    public suspend fun thumbnail(id: String): ByteArray? = picture(id, "thumbnail")

    /** The JPEG of at most 2048 pixels that the server made; null when there is none. */
    public suspend fun preview(id: String): ByteArray? = picture(id, "preview")

    private suspend fun picture(
        id: String,
        rendition: String,
    ): ByteArray? =
        try {
            val request = Request.Builder().url(api.url("$AREA/assets/$id/$rendition")).build()
            inside { api.exchange(request) { it.body.bytes() } }
        } catch (e: ApiException.Refused) {
            if (e.status != 404) throw e
            null
        }

    /** The video of the photo or video with this [id] for one player, as [Library.video] has that of the library. */
    public fun video(
        id: String,
        codecs: Set<VideoCodec>,
        original: Boolean,
    ): VideoFile = api.videoOf("$AREA/assets/$id", codecs, original)

    /** Loads what a player asks for of a [video]. */
    public val calls: Call.Factory get() = api.calls

    private companion object {
        val NOTHING = JsonObject(emptyMap())
    }
}
