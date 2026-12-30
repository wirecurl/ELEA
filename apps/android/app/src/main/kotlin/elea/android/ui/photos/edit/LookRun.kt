package elea.android.ui.photos.edit

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import elea.android.ui.photos.WHOLE
import elea.android.ui.photos.decode
import elea.android.ui.photos.decoding
import elea.core.ApiException
import elea.core.PhotoSize
import elea.engine.Colour
import elea.engine.Exposing
import elea.engine.LookTable
import elea.engine.Pattern
import elea.engine.Pixels
import elea.engine.Shown
import elea.store.Library
import elea.store.Restyled
import elea.store.Restyling
import elea.store.Stylable
import elea.store.Unstyled
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.NonCancellable
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext

/** Photos worked on at once; the rest of the phone is for the page, which stays smooth. */
private const val AT_ONCE = 2

/** Why a look could not be fitted to a photo; the first of them explains the most. */
internal enum class Unfit {
    OFFLINE,

    /** The server has no thumbnail of the photo yet. */
    NOT_READY,

    FAILED,
}

/** What there is to fit a look by, or why there is nothing. */
internal class Found<T>(
    val it: T?,
    val problem: Unfit?,
)

/** What of the library a [LookRun] needs. */
internal interface LookRunStore {
    /** What the server draws, which is a level of [Library.serverEditing]. */
    val editing: Int

    suspend fun stylable(keys: LongArray): Stylable

    /** Null when nothing can be laid on it any more. */
    suspend fun unstyled(key: Long): Unstyled?

    /** The server's of the photo without its edit. Without [fetch] only one that is kept here. */
    suspend fun thumbnail(
        key: Long,
        fetch: Boolean,
    ): Found<Pixels>

    suspend fun table(
        sha256: String,
        fetch: Boolean,
    ): Found<ByteArray>

    /** Null when it was not possible, which is told elsewhere. */
    suspend fun restyle(
        photos: List<Restyled>,
        style: String,
    ): Saved?
}

/** What came of saving a look. */
internal sealed interface Saved {
    /** How many photos it changed, and what takes it back; null for none. */
    class Done(
        val edit: Pair<Int, suspend () -> Unit>?,
    ) : Saved

    /** Nothing, as the photos with these [keys] were edited since. */
    class Overtaken(
        val keys: List<Long>,
    ) : Saved
}

private class LibraryRuns(
    private val library: Library,
) : LookRunStore {
    override val editing get() = library.serverEditing.level.value

    override suspend fun stylable(keys: LongArray) = library.stylable(keys)

    override suspend fun unstyled(key: Long) = library.unstyled(key)

    override suspend fun thumbnail(
        key: Long,
        fetch: Boolean,
    ): Found<Pixels> {
        val file = found { library.thumbnailOfFile(key, fetch) }
        if (file.it == null) return Found(null, file.problem ?: Unfit.OFFLINE)
        val picture = decode(file.it, WHOLE) ?: return Found(null, Unfit.FAILED)
        return Found(withContext(decoding) { picture.toPixels() }, null)
    }

    override suspend fun table(
        sha256: String,
        fetch: Boolean,
    ): Found<ByteArray> {
        val table = found { library.presets.table(sha256, fetch) }
        return if (table.it == null) Found(null, table.problem ?: if (fetch) Unfit.FAILED else Unfit.OFFLINE) else table
    }

    override suspend fun restyle(
        photos: List<Restyled>,
        style: String,
    ): Saved? =
        library.restyle(photos, style)?.let { restyling ->
            when (restyling) {
                is Restyling.Overtaken -> {
                    Saved.Overtaken(restyling.keys)
                }

                is Restyling.Done -> {
                    Saved.Done(restyling.undo?.let { it.count to suspend { library.undo(it) } })
                }
            }
        }

    private suspend fun <T> found(ask: suspend () -> T?): Found<T> =
        try {
            Found(ask(), null)
        } catch (e: ApiException) {
            val problem =
                when (e) {
                    is ApiException.Unreachable, is ApiException.Unexpected -> Unfit.OFFLINE
                    is ApiException.Refused -> if (e.code == "not_ready") Unfit.NOT_READY else Unfit.FAILED
                }
            Found(null, problem)
        }
}

/** What a [LookRun] is for: the photos, and how many others were picked that stay as they are. */
internal class LookQuestion(
    val keys: List<Long>,
    val videos: Int,
    val later: Int,
)

/** The photos a run left out, and why. */
internal class Missed(
    val keys: List<Long>,
    val problem: Unfit,
)

/**
 * Lays a look or preset on many photos, fitted to each of them. All of them are saved at once at the end; until then it
 * can be stopped without a trace. It outlasts a rotation.
 */
@Stable
internal class LookRun(
    private val store: LookRunStore,
    /** Takes what there is to tell once the question is closed. */
    private val tell: (EditMade) -> Unit,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
    private val desk: CoroutineDispatcher = Dispatchers.Default.limitedParallelism(AT_ONCE),
) : RetainObserver {
    /** Null while nothing is asked. */
    var question by mutableStateOf<LookQuestion?>(null)
        private set

    /** Those of the last run, for which the next one is. */
    var missed by mutableStateOf<Missed?>(null)
        private set

    var isRunning by mutableStateOf(false)
        private set

    /** How many photos the run has looked at. */
    var done by mutableIntStateOf(0)
        private set

    /** Of what the runs since the question did. */
    private val edits = ArrayList<Pair<Int, suspend () -> Unit>>()

    /** Whether some photos have the look by now. */
    var hasSaved by mutableStateOf(false)
        private set

    private var run: Job? = null

    /** What the last run laid on the photos. */
    private var pattern: Pattern? = null

    /** How many photos the next run is for, or the one that runs. */
    val count: Int get() = (missed?.keys ?: question?.keys).orEmpty().size

    /** Asks for a look for the photos with these [keys]. */
    fun ask(keys: LongArray) {
        if (question != null) return
        work.launch {
            val found = store.stylable(keys)
            if (question != null) return@launch
            if (found.keys.isEmpty()) {
                tell(EditMade(if (found.later > 0) Edited.LATER else Edited.NO_PHOTOS))
            } else {
                question = LookQuestion(found.keys, found.videos, found.later)
            }
        }
    }

    /** Lays a [pattern] on the photos, or on those that were [missed]. */
    fun start(pattern: Pattern) {
        val asked = question ?: return
        if (isRunning) return
        this.pattern = pattern
        isRunning = true
        done = 0
        run =
            work.launch {
                lay(pattern, asked, missed?.keys ?: asked.keys)
                if (question === asked) isRunning = false
            }
    }

    /** Lays the same on those that were [missed]. */
    fun retry() {
        pattern?.let(::start)
    }

    /** Closes the question and stops what is on its way, which leaves nothing behind. */
    fun close() {
        run?.cancel()
        end(hasRun = false)
    }

    /** Tells what was done. When nothing was, that is worth a word only if the run came to its end. */
    private fun end(hasRun: Boolean) {
        if (question == null) return
        question = null
        missed = null
        isRunning = false
        hasSaved = false
        val all = edits.toList().also { edits.clear() }
        if (all.isNotEmpty()) {
            tell(all)
        } else if (hasRun) {
            tell(EditMade(Edited.UNCHANGED))
        }
    }

    private fun tell(edits: List<Pair<Int, suspend () -> Unit>>) =
        tell(
            EditMade(Edited.STYLED, edits.sumOf { it.first }) { edits.asReversed().forEach { (_, undo) -> undo() } },
        )

    private suspend fun lay(
        pattern: Pattern,
        asked: LookQuestion,
        keys: List<Long>,
    ) {
        val made = LinkedHashMap<Long, Restyled>()
        val left = LinkedHashMap<Long, Unfit>()
        var open = keys
        val tables = Tables()
        try {
            while (true) {
                done = made.size + left.size
                val found = layEach(pattern, open, tables)
                open.zip(found).forEach { (key, laid) ->
                    if (laid is Laid.On) made[key] = laid.photo
                    if (laid is Laid.Not) left[key] = laid.problem
                }
                // Stopped halfway, nobody would learn how to undo it.
                val overtaken =
                    withContext(NonCancellable) { save(made.values.toList(), pattern, asked) }
                // Stopped just then, there may be another question by now.
                if (question !== asked) return
                if (overtaken == null) return end(hasRun = false)
                if (overtaken.isEmpty()) break
                made -= overtaken.toSet()
                open = overtaken
            }
        } finally {
            tables.close()
        }
        missed = if (left.isEmpty()) null else Missed(left.keys.toList(), left.values.min())
        if (left.isEmpty()) end(hasRun = true)
    }

    /**
     * The keys of those that were edited meanwhile, for which nothing is saved; null when it could not be, which only a
     * page that is closed lets the user read.
     */
    private suspend fun save(
        photos: List<Restyled>,
        pattern: Pattern,
        asked: LookQuestion,
    ): List<Long>? =
        when (val saved = store.restyle(photos, pattern.text)) {
            null -> {
                null
            }

            is Saved.Overtaken -> {
                saved.keys
            }

            is Saved.Done -> {
                saved.edit?.let {
                    if (question === asked) {
                        edits += it
                        hasSaved = true
                    } else {
                        // Closed too late to stop it.
                        tell(listOf(it))
                    }
                }
                emptyList()
            }
        }

    private sealed interface Laid {
        class On(
            val photo: Restyled,
        ) : Laid

        class Not(
            val problem: Unfit,
        ) : Laid

        /** Or edited by a later app by now. */
        data object Gone : Laid
    }

    /** The tables of imported looks, each of which is read once. */
    private inner class Tables {
        private val lock = Mutex()
        private val read = HashMap<String, Pair<LookTable?, Unfit?>>()

        suspend fun of(
            sha256: String,
            fetch: Boolean,
        ): Pair<LookTable?, Unfit?> =
            lock.withLock {
                read.getOrPut(sha256) {
                    val found = store.table(sha256, fetch)
                    val table = found.it?.let { LookTable.of(sha256, it) }
                    table to (found.problem ?: Unfit.FAILED.takeIf { table == null })
                }
            }

        fun close() = read.values.forEach { (table) -> table?.close() }
    }

    /** What each of the photos with these [keys] is with the [pattern]. */
    private suspend fun layEach(
        pattern: Pattern,
        keys: List<Long>,
        tables: Tables,
    ): List<Laid> {
        val waiting = keys.withIndex().iterator()
        val found = arrayOfNulls<Laid>(keys.size)
        // Each further photo would wait as long in vain.
        var isOffline = false
        coroutineScope {
            List(AT_ONCE) {
                async {
                    // On the thread of the page, as all that is shared.
                    while (waiting.hasNext()) {
                        val (index, key) = waiting.next()
                        val laid = lay(pattern, key, fetch = !isOffline, tables)
                        if (laid is Laid.Not && laid.problem == Unfit.OFFLINE) isOffline = true
                        found[index] = laid
                        done += 1
                    }
                }
            }.awaitAll()
        }
        return found.map(::checkNotNull)
    }

    private suspend fun lay(
        pattern: Pattern,
        key: Long,
        fetch: Boolean,
        tables: Tables,
    ): Laid {
        val photo = store.unstyled(key) ?: return Laid.Gone
        val colour = Colour.of(photo.colour)
        val exposing = colour.withoutStyle().exposing(photo.masks, store.editing)
        if (pattern.isExact) return on(photo, withContext(desk) { colour.with(pattern, exposing) }, exposing)
        val (table, lacking) = pattern.tableFor(colour)?.let { tables.of(it, fetch) } ?: (null to null)
        if (lacking != null) return Laid.Not(lacking)
        val thumbnail = store.thumbnail(key, fetch)
        val pixels = thumbnail.it ?: return Laid.Not(thumbnail.problem ?: Unfit.FAILED)
        val (width, height) = photo.size ?: PhotoSize(pixels.width, pixels.height)
        val shown = Shown(EDITS.encodeToString(photo.edit), width, height)
        return on(photo, withContext(desk) { colour.with(pattern, exposing, shown, pixels, table) }, exposing)
    }

    private fun on(
        photo: Unstyled,
        colour: Colour?,
        exposing: Exposing,
    ): Laid {
        val settled = colour?.settled(photo.masks, exposing) ?: return Laid.Not(Unfit.FAILED)
        return Laid.On(Restyled(photo, settled.text))
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

@Composable
internal fun rememberLookRun(
    library: Library,
    edits: PhotoEdits,
): LookRun = retain(library, edits) { LookRun(LibraryRuns(library), edits::tell) }
