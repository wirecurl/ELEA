package elea.android.ui.photos

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import elea.core.ApiException
import elea.store.Asset
import elea.store.Library
import elea.store.NoRoom
import elea.store.PhoneFile
import elea.store.SavedFile
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.io.File
import java.util.UUID
import kotlin.time.Duration.Companion.days

/** A file as another app gets it. */
internal sealed interface Handed {
    /** The phone's own file, as it is. */
    data class Own(
        val file: PhoneFile,
    ) : Handed

    /** A file of the server, saved for this. */
    data class Saved(
        val file: File,
        val mimeType: String,
    ) : Handed
}

/** Where the files to share come from. */
internal interface Originals {
    suspend fun onPhone(key: Long): PhoneFile?

    suspend fun onServer(key: Long): Asset?

    /** False when the server no longer has it. */
    suspend fun save(
        asset: Asset,
        target: File,
        onBytes: (Long) -> Unit,
    ): Boolean

    /**
     * Saves only the part that shows of a trimmed video. While the server is still making that, it waits and says so to
     * [onWaiting]. Null when the server no longer has it.
     */
    suspend fun savePart(
        asset: Asset,
        target: (mimeType: String) -> File,
        onWaiting: () -> Unit,
        onBytes: (Long) -> Unit,
    ): SavedFile?

    /** Whether it is seen through an album of others alone. */
    suspend fun isInAlbum(key: Long): Boolean

    /** Waits as [savePart] does. Null when the album no longer shows it. */
    suspend fun saveShared(
        key: Long,
        directory: File,
        onWaiting: () -> Unit,
        onBytes: (Long) -> Unit,
    ): SavedFile?
}

internal fun originalsOf(library: Library) =
    object : Originals {
        override suspend fun onPhone(key: Long) = library.phone.toHandOut(key)

        override suspend fun onServer(key: Long) = library.asset(key).first()

        override suspend fun save(
            asset: Asset,
            target: File,
            onBytes: (Long) -> Unit,
        ) = library.save(asset, target, onBytes)

        override suspend fun savePart(
            asset: Asset,
            target: (mimeType: String) -> File,
            onWaiting: () -> Unit,
            onBytes: (Long) -> Unit,
        ) = library.savePart(asset, target, onWaiting, onBytes)

        override suspend fun isInAlbum(key: Long) = library.sharedPicture(key).first() != null

        override suspend fun saveShared(
            key: Long,
            directory: File,
            onWaiting: () -> Unit,
            onBytes: (Long) -> Unit,
        ) = library.saveShared(key, directory, onWaiting, onBytes)
    }

/** Gets the files of photos ready for another app: the phone's own at once, the others from the server first. */
@Stable
internal class Sharing(
    private val scope: CoroutineScope,
    private val originals: Originals,
    /** Where the originals of the server lie for the other app; for a day, since nobody says when it is done. */
    private val directory: File,
    private val now: () -> Long = System::currentTimeMillis,
) {
    enum class Problem {
        TOO_MANY,
        OFFLINE,
        SERVER,
        STORAGE,
        GONE,
        NOT_DRAWN,
        NOT_ALLOWED,

        /** The part of a trimmed video, of which the phone may well have the whole. */
        PART_OFFLINE,
        PART_NOT_MADE,
    }

    sealed interface State {
        /**
         * The files come from the server: the one numbered [item] of [items], and how much of all is there, of
         * the [total] if it is known.
         */
        @Stable
        class Fetching(
            val items: Int,
            val total: Long?,
        ) : State {
            var item by mutableIntStateOf(1)
                internal set

            /** Whether the server is still making this one. */
            var isWaiting by mutableStateOf(false)
                internal set

            /** Told by the thread that writes, which may do so once more after all was given up. */
            var bytes by mutableLongStateOf(0)
                internal set
        }

        data class Ready(
            val files: List<Handed>,
        ) : State

        data class Failed(
            val problem: Problem,
        ) : State
    }

    /** Null while there is nothing to tell. */
    var state: State? by mutableStateOf(null)
        private set

    private var job: Job? = null
    private var keys = emptyList<Long>()

    /** Whether what it saves is the part of a trimmed video. */
    private var isPart = false

    init {
        // Not only when something is shared again: the photo may be from an album that is no longer shared.
        scope.launch { deleteOld() }
    }

    fun start(keys: List<Long>) {
        this.keys = keys
        job?.cancel()
        state = null
        if (keys.size > MOST) {
            state = State.Failed(Problem.TOO_MANY)
            return
        }
        job = scope.launch { state = prepare(keys) }
    }

    fun retry() = start(keys)

    /** Ends it, or takes back what it told. */
    fun dismiss() {
        job?.cancel()
        job = null
        state = null
    }

    private suspend fun prepare(keys: List<Long>): State {
        val target = directory.resolve(UUID.randomUUID().toString())
        var ready = false
        isPart = false
        try {
            deleteOld()
            val files = files(keys, target)
            ready = files.isNotEmpty()
            return if (ready) State.Ready(files) else State.Failed(Problem.GONE)
        } catch (_: ApiException.Unreachable) {
            return State.Failed(if (isPart) Problem.PART_OFFLINE else Problem.OFFLINE)
        } catch (e: ApiException) {
            return State.Failed(
                when ((e as? ApiException.Refused)?.code) {
                    "downloads_not_allowed" -> Problem.NOT_ALLOWED
                    "rendition_unavailable" -> if (isPart) Problem.PART_NOT_MADE else Problem.SERVER
                    else -> Problem.SERVER
                },
            )
        } catch (_: NotDrawn) {
            return State.Failed(Problem.NOT_DRAWN)
        } catch (_: NoRoom) {
            return State.Failed(Problem.STORAGE)
        } finally {
            if (!ready) target.deleteRecursively()
        }
    }

    /** None when one of them is gone: whoever shares ten photos must not send nine unawares. */
    private suspend fun files(
        keys: List<Long>,
        target: File,
    ): List<Handed> {
        val sources =
            keys.map { key ->
                originals.onPhone(key)?.let(Source::Phone)
                    ?: originals.onServer(key)?.let(Source::Server)
                    ?: Source.Album(key).takeIf { originals.isInAlbum(key) }
                    ?: return emptyList()
            }
        val assets = sources.filterIsInstance<Source.Server>().map { it.asset }
        // The server's file still shows what an edit is to take away.
        if (assets.any { it.isRedrawn }) throw NotDrawn()
        val fetched = sources.filter { it !is Source.Phone }
        // How large a part is nobody knows before it is there.
        val isKnown = assets.size == fetched.size && assets.all { it.trim == null }
        val total = if (isKnown) assets.sumOf { it.shown.size } else null
        val fetching = State.Fetching(fetched.size, total)
        if (fetched.isNotEmpty()) state = fetching
        var before = 0L
        var item = 0
        return sources.map { source ->
            if (source is Source.Phone) return@map Handed.Own(source.file)
            val directory = target.resolve("${item++}")
            fetching.item = item
            withContext(Dispatchers.IO) { directory.mkdirs() }
            val saved =
                save(source, directory, onWaiting = { fetching.isWaiting = true }) {
                    fetching.isWaiting = false
                    fetching.bytes = before + it
                } ?: return emptyList()
            fetching.isWaiting = false
            before = fetching.bytes
            saved
        }
    }

    private suspend fun save(
        source: Source,
        directory: File,
        onWaiting: () -> Unit,
        onBytes: (Long) -> Unit,
    ): Handed? =
        when (source) {
            is Source.Phone -> {
                Handed.Own(source.file)
            }

            is Source.Server -> {
                val asset = source.asset
                isPart = asset.trim != null
                if (isPart) {
                    originals
                        .savePart(asset, { directory.resolve(partName(asset, it)) }, onWaiting, onBytes)
                        ?.let { Handed.Saved(it.file, it.mimeType ?: "video/*") }
                } else {
                    val file = directory.resolve(fileName(asset))
                    val type = asset.shown.mimeType ?: if (asset.isVideo) "video/*" else "image/*"
                    if (originals.save(asset, file, onBytes)) Handed.Saved(file, type) else null
                }
            }

            is Source.Album -> {
                isPart = false
                originals.saveShared(source.key, directory, onWaiting, onBytes)?.let {
                    Handed.Saved(it.file, it.mimeType ?: "*/*")
                }
            }
        }

    private suspend fun deleteOld() =
        withContext(Dispatchers.IO) {
            val old = now() - 1.days.inWholeMilliseconds
            directory
                .listFiles()
                .orEmpty()
                .filter { it.lastModified() < old }
                .forEach { it.deleteRecursively() }
        }

    private class NotDrawn : Exception()

    private sealed interface Source {
        class Phone(
            val file: PhoneFile,
        ) : Source

        class Server(
            val asset: Asset,
        ) : Source

        class Album(
            val key: Long,
        ) : Source
    }

    companion object {
        /** More addresses than this may not fit into what Android passes from one app to another. */
        const val MOST = 500
    }
}

/** A name the file system takes, whatever the server says. */
internal fun fileName(asset: Asset): String {
    val name =
        asset.shown.name
            .orEmpty()
            .map { if (it == '/' || it == '\\' || it.isISOControl()) '_' else it }
            .joinToString("")
            .trim('.', ' ')
            .takeLast(80)
    return name.ifEmpty { if (asset.isVideo) "video" else "photo" }
}

/** The name of the part of a trimmed video of this type, as the server names it in a download. */
internal fun partName(
    asset: Asset,
    mimeType: String,
): String {
    val name = fileName(asset).let { it.substringBeforeLast('.', it) }
    return "$name-trimmed.${if (mimeType == "video/quicktime") "mov" else "mp4"}"
}

/** The most precise type that all of [types] are of. */
internal fun commonType(types: List<String>): String =
    types.distinct().singleOrNull()
        ?: types
            .map { it.substringBefore('/') }
            .distinct()
            .singleOrNull()
            ?.let { "$it/*" }
        ?: "*/*"
