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

    /** An original of the server, saved for this. */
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
}

internal fun originalsOf(library: Library) =
    object : Originals {
        override suspend fun onPhone(key: Long) = library.phone.picture(key)

        override suspend fun onServer(key: Long) = library.asset(key).first()

        override suspend fun save(
            asset: Asset,
            target: File,
            onBytes: (Long) -> Unit,
        ) = library.save(asset, target, onBytes)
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
    enum class Problem { TOO_MANY, OFFLINE, SERVER, STORAGE, GONE, NOT_DRAWN }

    sealed interface State {
        /** The originals come from the server: the one numbered [item] of [items], and how much of all is there. */
        @Stable
        class Fetching(
            val items: Int,
            val total: Long,
        ) : State {
            var item by mutableIntStateOf(1)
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
        try {
            withContext(Dispatchers.IO) { deleteOld() }
            val files = files(keys, target)
            ready = files.isNotEmpty()
            return if (ready) State.Ready(files) else State.Failed(Problem.GONE)
        } catch (_: ApiException.Unreachable) {
            return State.Failed(Problem.OFFLINE)
        } catch (_: ApiException) {
            return State.Failed(Problem.SERVER)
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
                    ?: return emptyList()
            }
        val assets = sources.filterIsInstance<Source.Server>().map { it.asset }
        // The server's file still shows what an edit is to take away.
        if (assets.any { it.isRedrawn }) throw NotDrawn()
        val fetching = State.Fetching(assets.size, assets.sumOf { it.shown.size })
        if (assets.isNotEmpty()) state = fetching
        var before = 0L
        val saved =
            assets.mapIndexed { index, asset ->
                fetching.item = index + 1
                val file = target.resolve("$index").resolve(fileName(asset))
                withContext(Dispatchers.IO) { file.parentFile?.mkdirs() }
                if (!originals.save(asset, file) { fetching.bytes = before + it }) return emptyList()
                before += asset.shown.size
                Handed.Saved(file, asset.shown.mimeType ?: if (asset.isVideo) "video/*" else "image/*")
            }
        val next = saved.iterator()
        return sources.map { if (it is Source.Phone) Handed.Own(it.file) else next.next() }
    }

    private fun deleteOld() {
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

/** The most precise type that all of [types] are of. */
internal fun commonType(types: List<String>): String =
    types.distinct().singleOrNull()
        ?: types
            .map { it.substringBefore('/') }
            .distinct()
            .singleOrNull()
            ?.let { "$it/*" }
        ?: "*/*"
