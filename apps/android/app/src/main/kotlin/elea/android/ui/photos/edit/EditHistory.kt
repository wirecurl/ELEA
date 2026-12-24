package elea.android.ui.photos.edit

import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.mutableStateSetOf
import androidx.compose.runtime.setValue
import elea.core.PhotoDraft
import elea.core.PhotoSize
import elea.engine.Colour
import elea.engine.History
import elea.engine.LookTable
import elea.engine.Pixels
import elea.engine.Stage
import elea.engine.Subject
import elea.engine.Words
import elea.store.Library
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.withContext

/** So many tiles are kept, a few screens of them. */
private const val MOST_TILES = 60

/** Null when what the server says is no history. */
private fun historyOf(
    text: String,
    size: PhotoSize,
): History? =
    try {
        History(text, size.width, size.height)
    } catch (_: RuntimeException) {
        null
    }

/** What of the library an [EditHistory] needs. */
internal interface HistoryStore {
    /** The edits of the photo that were ever saved, in the JSON of the server; null when it cannot be asked. */
    suspend fun saved(): String?

    /** Null when it cannot be had. */
    suspend fun table(sha256: String): ByteArray?
}

internal class LibraryHistory(
    private val library: Library,
    private val key: Long,
) : HistoryStore {
    override suspend fun saved() = unlessRefused { library.editHistory(key) }

    override suspend fun table(sha256: String) = unlessRefused { library.presets.table(sha256) }
}

/** What a photo can be gone back to: the steps since it was opened, and the edits that were ever saved. */
@Stable
internal class EditHistory(
    private val state: EditorState,
    private val store: HistoryStore,
    /** Pixels along each side of a tile. */
    private val side: Int,
    private val desk: CoroutineDispatcher = Dispatchers.Default.limitedParallelism(1),
    /** The photo without its edit, small. */
    private val photo: () -> Pixels,
) : AutoCloseable {
    enum class Reading { ASKED, DONE, FAILED }

    /** Something to go back to. */
    sealed interface Place {
        /** One of the steps since the photo was opened. */
        data class Since(
            val step: Int,
        ) : Place

        /** One of the edits that were saved, the oldest first, or a [step] on the way to it. */
        data class Saved(
            val version: Int,
            val step: Int? = null,
        ) : Place

        data object Original : Place
    }

    data class Row(
        val place: Place,
        /** What it changed in the one before; null for what was there first. */
        val words: Words?,
        val isKnown: Boolean = true,
        /** Whether the photo shows as this now. */
        val isCurrent: Boolean = false,
        /** The saved edit it is, but not for the steps on the way to that. */
        val version: History.Version? = null,
        val isOpen: Boolean = false,
    ) {
        /** Whether it is among what was saved. */
        val isSaved: Boolean get() = place !is Place.Since
    }

    var reading by mutableStateOf(Reading.ASKED)
        private set
    private var saved: History? by mutableStateOf(null)
    private val open = mutableStateSetOf<Long>()
    private var subject: Subject? = null
    private var isClosed = false
    private val tiles =
        object : LinkedHashMap<Stage, Pixels>(MOST_TILES, 0.75f, true) {
            override fun removeEldestEntry(eldest: Map.Entry<Stage, Pixels>) = size > MOST_TILES
        }

    /** The newest first. */
    val rows: List<Row> by derivedStateOf(::list)

    /** Asks the server for what was saved, unless it has told that. */
    suspend fun read() {
        if (saved != null) return
        reading = Reading.ASKED
        val text = store.saved()
        val size = state.draft.size
        // Kept there, since it would not be closed if this was called off on its way back.
        withContext(desk) {
            if (text != null && saved == null && !isClosed) saved = historyOf(text, size)
        }
        reading = if (saved == null) Reading.FAILED else Reading.DONE
    }

    private fun list(): List<Row> {
        val trail = state.trail
        val (width, height) = state.draft.size
        val words = Stage.words(trail.steps.map { it.stage }, width, height)
        val versions = saved?.versions.orEmpty()
        val newest = if (versions.isEmpty()) Place.Original else Place.Saved(versions.lastIndex)
        // What the photo was opened with is the newest of them, unless that is not on the server yet.
        val isNewest = saved != null && stageOf(newest).isSame(trail.steps.first().stage)

        fun isShown(place: Place) = isNewest && trail.at == 0 && place == newest
        return buildList {
            for (step in trail.steps.indices.reversed()) {
                if (step == 0 && (isNewest || reading == Reading.ASKED)) continue
                add(Row(Place.Since(step), words[step].takeIf { step > 0 }, isCurrent = trail.at == step))
            }
            for ((index, version) in versions.withIndex().reversed()) {
                val place = Place.Saved(index)
                val isOpen = version.id in open
                add(Row(place, version.words, version.isKnown, isShown(place), version, isOpen))
                if (!isOpen) continue
                version.steps.withIndex().reversed().forEach { (step, taken) ->
                    add(Row(place.copy(step = step), taken.words, taken.isKnown))
                }
            }
            if (saved != null) add(Row(Place.Original, words = null, isCurrent = isShown(Place.Original)))
        }
    }

    private fun stageOf(place: Place): Stage =
        when (place) {
            is Place.Since -> state.trail.steps[place.step].stage
            is Place.Saved -> checkNotNull(saved).stage(place.version, place.step)
            Place.Original -> Step(PhotoDraft(state.draft.size)).stage
        }

    /** Shows the steps on the way to a saved edit, or hides them. */
    fun toggle(version: History.Version) {
        if (!open.remove(version.id)) open.add(version.id)
    }

    /** Has the photo show as it did. Nothing is lost by that: what was saved shows again as a step of its own. */
    fun goTo(row: Row) {
        when {
            !row.isKnown || row.isCurrent -> {
                return
            }

            row.place is Place.Since -> {
                state.goTo(row.place.step)
            }

            else -> {
                state.change(Step.of(stageOf(row.place), state.draft.size))
            }
        }
    }

    /** The middle of the photo as it was then; null when that cannot be drawn. */
    suspend fun tile(row: Row): Pixels? {
        if (!row.isKnown) return null
        val stage = stageOf(row.place)
        tiles[stage]?.let { return it }
        val sha256 = LookTable.neededBy(Colour.of(stage.colour).adjustments)
        val bytes = sha256?.let { store.table(it) }
        val tile =
            withContext(desk) {
                if (isClosed) return@withContext null
                val about = subject ?: photo().let { Subject(it, it) }.also { subject = it }
                val table = sha256?.let { LookTable.of(it, bytes ?: return@withContext null) }
                table.use { about.tile(stage, side, it) }
            }
        return tile?.also { tiles[stage] = it }
    }

    /** Whatever is being worked out ends first. */
    override fun close() =
        desk.asExecutor().execute {
            isClosed = true
            subject?.close()
            saved?.close()
        }
}
