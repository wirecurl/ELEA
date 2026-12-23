package elea.android.ui.received

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.ViewModel
import androidx.lifecycle.viewModelScope
import elea.backup.Backup
import elea.backup.ShareTarget
import elea.backup.SharedFile
import elea.backup.Taken
import elea.backup.TargetAlbum
import elea.media.MediaKey
import elea.store.AlbumChange
import elea.store.Change
import elea.store.KnownFile
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlin.time.Duration.Companion.seconds

/** The shared files the server has refused. */
internal val Backup.refusedShares: Flow<Set<MediaKey>>
    get() = failed.map { files -> files.filter { it.isShared }.map { it.key }.toSet() }

/** Where shared files go. */
internal interface Intake {
    suspend fun take(file: Handout): Taken

    fun drop(files: List<SharedFile>)

    suspend fun known(hashes: List<String>): Map<String, KnownFile>

    /** The shared files the server has refused so far. */
    suspend fun refused(): Set<MediaKey>

    /** False when the phone could not keep it or nobody is signed in any more. */
    suspend fun send(
        files: List<SharedFile>,
        target: ShareTarget,
    ): Boolean

    /** Moves what the library has already to the shared one. */
    suspend fun share(keys: LongArray): Boolean

    suspend fun change(albums: List<AlbumChange>): Boolean
}

internal fun intakeOf(
    backup: Backup,
    library: Library,
) = object : Intake {
    override suspend fun take(file: Handout) =
        backup.take(name = withContext(Dispatchers.IO) { file.name() }, open = file.open)

    override fun drop(files: List<SharedFile>) = backup.drop(files)

    override suspend fun known(hashes: List<String>): Map<String, KnownFile> {
        // The library follows the server only while the app itself is open. What it still lacks, the server recognises.
        withTimeoutOrNull(LONGEST_SYNC) { library.refresh() }
        return library.known(hashes)
    }

    override suspend fun refused() = backup.refusedShares.first()

    override suspend fun send(
        files: List<SharedFile>,
        target: ShareTarget,
    ) = backup.send(files, target)

    override suspend fun share(keys: LongArray) = library.change(Change.SHARE, keys)

    override suspend fun change(albums: List<AlbumChange>) = library.change(albums)
}

private val LONGEST_SYNC = 3.seconds

/** Takes what another app [handed] over: a copy at once, and the way to the server once the user said where it goes. */
@Stable
internal class Receiving(
    private val handed: List<Handout>,
    private val intake: Intake,
    scope: CoroutineScope = CoroutineScope(Dispatchers.Main.immediate + SupervisorJob()),
) : ViewModel(scope) {
    sealed interface State {
        /** The file numbered [file] of [files] is being copied. */
        @Stable
        class Copying(
            val files: Int,
        ) : State {
            var file by mutableIntStateOf(1)
                internal set
        }

        class Ready(
            /** What the library does not have, as far as the phone knows. */
            val files: List<SharedFile>,
            /** What it has already and shows. */
            val known: List<KnownFile>,
            /** How many of the files are in its trash, where they stay. */
            val trashed: Int,
            val refused: Map<Taken.Refused, Int>,
        ) : State {
            fun canSend(
                toShared: Boolean,
                toAlbums: Boolean,
            ) = files.isNotEmpty() || (toShared && known.any { !it.isShared }) || (toAlbums && known.isNotEmpty())
        }

        data object Sending : State

        class Sent(
            /** Whether files are to be uploaded for it. */
            val uploads: Boolean,
            /** Whether what the library had already went where it should too. */
            val whole: Boolean,
            /** What had been refused before, which is none of its business. */
            val refusedBefore: Set<MediaKey>,
        ) : State
    }

    var state: State by mutableStateOf(State.Copying(handed.size))
        private set

    /** Whether the last try to send failed. */
    var failed by mutableStateOf(false)
        private set

    /** Whether the user wants it in the shared library. */
    var toShared by mutableStateOf(false)

    /** Albums the user thought of here, which exist only once something is sent to them. */
    var made by mutableStateOf(emptyList<AlbumChange.Create>())
        private set

    /** The ids of the albums it goes to. */
    var albums by mutableStateOf(emptyList<String>())
        private set

    private var copies = emptyList<SharedFile>()
    private var copying: Job = viewModelScope.launch { copy() }

    /** Copies everything once more, as when Android now gives more of it. */
    fun again() {
        if (state is State.Sending || state is State.Sent) return
        copying.cancel()
        drop()
        copying = viewModelScope.launch { copy() }
    }

    fun choose(
        new: AlbumChange.Create?,
        ids: List<String>,
    ) {
        made += listOfNotNull(new)
        albums = listOfNotNull(new?.album) + ids
    }

    private suspend fun copy() {
        val progress = State.Copying(handed.size)
        state = progress
        val refused = mutableMapOf<Taken.Refused, Int>()
        handed.forEachIndexed { index, file ->
            progress.file = index + 1
            when (val taken = intake.take(file)) {
                is Taken.Refused -> {
                    refused.merge(taken, 1, Int::plus)
                }

                is Taken.Copied -> {
                    // Some apps hand over the same file twice.
                    if (copies.any { it.sha256 == taken.file.sha256 }) {
                        intake.drop(listOf(taken.file))
                    } else {
                        copies += taken.file
                    }
                }
            }
        }
        val known = intake.known(copies.map { it.sha256 })
        val (there, new) = copies.partition { it.sha256 in known }
        copies = new
        intake.drop(there)
        val (trashed, shown) = known.values.partition { it.isTrashed }
        state = State.Ready(new, shown.distinctBy { it.key }, trashed.size, refused)
    }

    /** Sends it to the user's own library or [toShared], and to the albums chosen. */
    fun send(toShared: Boolean) {
        val ready = state as? State.Ready ?: return
        if (!ready.canSend(toShared, albums.isNotEmpty())) return
        state = State.Sending
        failed = false
        // Once begun, it is done whole, also when the user leaves.
        viewModelScope.launch { withContext(NonCancellable) { state = send(ready, toShared) } }
    }

    private suspend fun send(
        ready: State.Ready,
        toShared: Boolean,
    ): State {
        val new = made.filter { it.album in albums }
        val target = ShareTarget(toShared, albums.map { id -> TargetAlbum(id, new.find { it.album == id }?.name) })
        val refusedBefore = intake.refused()
        copies = emptyList()
        if (ready.files.isNotEmpty() && !intake.send(ready.files, target)) {
            copies = ready.files
            failed = true
            return ready
        }
        val moved = if (toShared) ready.known.filter { !it.isShared } else emptyList()
        val keys = ready.known.map { it.key }.toLongArray()
        val added = if (keys.isEmpty()) emptyList() else albums.map { AlbumChange.Add(it, keys) }
        // A new album shows at once, before anything of it has arrived.
        val changes = new + added
        val changed = changes.isEmpty() || intake.change(changes)
        val shared = moved.isEmpty() || intake.share(moved.map { it.key }.toLongArray())
        return State.Sent(uploads = ready.files.isNotEmpty(), whole = changed && shared, refusedBefore)
    }

    private fun drop() {
        if (copies.isNotEmpty()) intake.drop(copies)
        copies = emptyList()
    }

    override fun onCleared() = drop()
}
