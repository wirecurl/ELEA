package elea.android.ui.photos.edit

import android.graphics.Bitmap
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.Offset
import elea.core.PhotoSize
import elea.core.Place
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import elea.engine.Finder
import elea.engine.Found
import elea.engine.NEW_SPOT_SIZE
import elea.engine.POOR
import elea.engine.SpotMark
import elea.engine.areValid
import elea.engine.marks
import elea.engine.movedBy
import elea.engine.outline
import elea.engine.size
import elea.engine.sources
import elea.engine.spotRadiusOf
import elea.engine.spotStroke
import elea.engine.stroke
import elea.engine.withSourceMoved
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlin.coroutines.CoroutineContext
import kotlin.math.max

/** How much of the longer side of the photo a screen reader moves a source by. */
private const val MOVE = 0.02

/** The longer side of the picture in which patches are looked for, as in `crates/retouch`. */
private const val SEARCHED = 1024

/** What there is to say about what was done last. */
internal enum class SpotNotice(
    /** Whether what was wanted is not there. */
    val isMissing: Boolean,
) {
    /** What the spot shows may not fit. */
    POOR(isMissing = false),

    /** Nothing in the photo fits. */
    NONE(isMissing = true),

    /** The photo takes no more. */
    FULL(isMissing = true),
}

/** A stroke that patches are being looked for. */
@Serializable
internal data class AwaitedSpot(
    val number: Int,
    val points: List<Place>,
    val radius: Double,
    val copies: Boolean,
    /** The spot that changes; without one it becomes another. */
    val replaces: RetouchSpot? = null,
    /** What that shows, which stays if it still can. */
    val patches: List<RetouchPiece>? = null,
)

/** Lines around a stroke along [points] with this [radius]. */
internal class SpotOutline(
    val points: List<Place>,
    val radius: Double,
) {
    val lines: List<List<Place>> = points.outline(radius)
}

/**
 * What an editor does with the spots of its photo, as `crates/editing` does for the desktop app (`spot_tool.rs`): what
 * they are to show is looked for one after the other, and only then are they part of the edit, each change as one step.
 */
@Stable
internal class SpotTool(
    private val state: EditorState,
    start: View = View(),
    private val work: CoroutineContext = Dispatchers.Default,
) : StageTool {
    @Serializable
    data class View(
        val index: Int = NOBODY,
        /** Whether a person chose it or changed it since, not the tool because it was set last. */
        val isByHand: Boolean = false,
        /** Of the next spot, as whether it copies. */
        val size: Double = NEW_SPOT_SIZE,
        val copies: Boolean = false,
        val showsMarks: Boolean = true,
        val awaited: List<AwaitedSpot> = emptyList(),
        /** How many were awaited so far. */
        val count: Int = 0,
        /** The spot whose source came to rest somewhere else, which is to be looked at. */
        val rested: RetouchSpot? = null,
        val notice: SpotNotice? = null,
    )

    private var view by mutableStateOf(start)
    private val spots get() = state.spots

    /** Which spot is chosen; -1 without one. */
    val index: Int get() = if (view.index in spots.indices) view.index else NOBODY
    val spot: RetouchSpot? get() = spots.getOrNull(index)

    /** What the chosen spot is to become. */
    private val change: AwaitedSpot? get() = spot?.let { spot -> view.awaited.find { it.replaces == spot } }

    /** The size while a slider changes it, for the chosen spot not before [settleSize]. */
    private var sizing: Double? by mutableStateOf(null)
    val isSizing: Boolean get() = sizing != null

    /** In parts of the longer side of the photo. */
    val radius: Double
        get() = sizing?.let(::spotRadiusOf) ?: (change?.radius ?: spot?.radius) ?: spotRadiusOf(view.size)

    /** Of the chosen spot, else of the next one. */
    val size: Double get() = sizing ?: if (spot == null) view.size else RetouchSpot(radius, pieces = emptyList()).size
    val copies: Boolean get() = spot?.copies ?: view.copies

    val notice: SpotNotice? get() = view.notice.takeIf { spoken === state.trail }

    /** What was done when something was said last; it is no longer so once more is done or undone. */
    private var spoken by mutableStateOf(state.trail)

    /** Whether the user wants to see where the spots are. */
    val showsMarks: Boolean get() = view.showsMarks

    /** Whether something is being looked for that is to be part of the edit. */
    val isSearching: Boolean get() = view.awaited.isNotEmpty()

    /** Whether nothing is to be seen but the photo. */
    var isFull by mutableStateOf(false)

    /** Whether marks show, by which alone anything can be taken hold of. */
    val hasMarks: Boolean get() = showsMarks && !isFull

    /** What a finger draws, and how far it has dragged the chosen spot. */
    var drawn: List<Place> by mutableStateOf(emptyList())
        private set
    private var moved: Place? by mutableStateOf(null)

    /** Where the finger is that drags something or draws. */
    var finger: Offset? by mutableStateOf(null)
        private set

    /** Where each spot is marked; null for one that the crop leaves out. */
    val marks: List<SpotMark?> by derivedStateOf {
        if (spots.isEmpty()) emptyList() else state.draft.run { spots.marks(geometry, size.width, size.height) }
    }

    /** Around the chosen spot, also where it is being dragged. */
    val outline: SpotOutline? by derivedStateOf {
        val stroke = spot?.let { spot -> change?.points ?: spot.stroke }
        val way = moved
        val points = if (stroke != null && way != null) stroke.movedBy(way) else stroke
        points?.let { SpotOutline(it, radius) }
    }

    /** Around what the chosen spot shows; empty while that is yet to be found. */
    val sourceOutlines: List<SpotOutline> by derivedStateOf {
        if (sourceMark == null) emptyList() else spot?.sources.orEmpty().map { SpotOutline(it, radius) }
    }

    /** Where the source of the chosen spot can be taken. */
    val sourceMark: SpotMark? get() = if (isUnsettled) null else marks.getOrNull(index)
    private val isUnsettled get() = moved != null || change?.let { it.patches == null } == true

    /** Whether the chosen spot is on its way, or something for it is being looked for. */
    val isChanging: Boolean get() = moved != null || change != null

    /** The strokes a loupe marks under a [finger], all else there being in the way of what that covers. */
    val aims: List<List<Place>>
        get() =
            when {
                drawn.isNotEmpty() -> listOf(listOf(drawn.last()))
                moved != null -> listOfNotNull(outline?.points)
                state.isMoving -> sourceOutlines.map { it.points }
                else -> emptyList()
            }

    /** The strokes that become spots once something for them is found. */
    val awaited: List<SpotOutline> by derivedStateOf {
        view.awaited.filter { it != change }.map { SpotOutline(it.points, it.radius) }
    }

    /** Whatever was held or said is no longer so. */
    private fun say(notice: SpotNotice?) {
        spoken = state.trail
        view = view.copy(notice = notice, rested = null)
    }

    /** What a person works with stays chosen, whatever is found meanwhile. */
    private fun keep() {
        view = view.copy(isByHand = true)
    }

    fun choose(index: Int) {
        val spot = spots.getOrNull(index) ?: return
        say(null)
        view = view.copy(index = index, isByHand = true, size = spot.size, copies = spot.copies)
    }

    /** Has none chosen, as something else is done to the photo. */
    fun leave() {
        say(null)
        view = view.copy(index = NOBODY, isByHand = false)
    }

    fun showMarks(isShown: Boolean) {
        view = view.copy(showsMarks = isShown)
    }

    fun resize(size: Double) {
        say(null)
        keep()
        sizing = size
        view = view.copy(size = size)
    }

    fun settleSize() {
        val size = sizing ?: return
        sizing = null
        val spot = spot ?: return
        val change = change
        if (RetouchSpot(change?.radius ?: spot.radius, pieces = emptyList()).size == size) return
        val patches = if (change == null) spot.pieces else change.patches
        await(change?.points ?: spot.stroke, spotRadiusOf(size), spot, patches)
    }

    fun copy(isOn: Boolean) {
        view = view.copy(copies = isOn)
        spot?.let { if (it.copies != isOn) state.change(exchanged(it.copy(copies = isOn))) }
    }

    fun delete(index: Int = this.index) {
        val gone = spots.getOrNull(index) ?: return
        say(null)
        view = view.copy(index = NOBODY, isByHand = false, awaited = view.awaited.filter { it.replaces != gone })
        state.retouch(spots.filterIndexed { other, _ -> other != index })
    }

    /** Moves the source of the chosen spot a step in the [way] a screen reader was told. */
    fun nudge(way: Offset) {
        val (mark, spot) = (sourceMark ?: return) to (spot ?: return)
        val map = StageMap(state.draft, Placement(1f, Offset.Zero))
        val step = way * (MOVE * state.draft.size.run { max(width, height) }).toFloat()
        val by = mark.source.wayTo(map.placeAt(map.pointOf(mark.source) + step))
        spot.withSourceMoved(by)?.let { state.change(exchanged(it)) }
        rest()
    }

    /** Takes back what was set last while something is being looked for it. Says whether there was something. */
    fun dropLast(): Boolean {
        if (!isSearching) return false
        view = view.copy(awaited = view.awaited.dropLast(1), notice = null)
        return true
    }

    /** The edit with this spot in place of the chosen one, which what is being looked for is then to become. */
    private fun exchanged(by: RetouchSpot): Step {
        val (old, chosen) = spot to index
        keep()
        say(null)
        var count = view.count
        val awaited =
            view.awaited.map {
                if (it.replaces != old) return@map it
                // What is found for it as it was is of no use.
                count += 1
                it.copy(number = count, copies = by.copies, replaces = by, patches = it.patches?.let { by.pieces })
            }
        view = view.copy(awaited = awaited, count = count)
        return state.now.with(spots.mapIndexed { index, other -> if (index == chosen) by else other })
    }

    /** Has patches looked for, no longer for what the same spot was to become before. */
    private fun await(
        points: List<Place>,
        radius: Double,
        replaces: RetouchSpot? = null,
        patches: List<RetouchPiece>? = null,
    ) {
        say(null)
        val others = view.awaited.filter { it.replaces == null || it.replaces != replaces }
        val next = AwaitedSpot(view.count + 1, points, radius, replaces?.copies ?: view.copies, replaces, patches)
        view = view.copy(awaited = others + next, count = next.number)
    }

    /** Has the source of the chosen spot looked at where it is now. */
    private fun rest() {
        view = view.copy(rested = spot)
    }

    /** Sets a spot along the [path] of a finger. */
    private fun add(path: List<Place>) {
        val strokes = view.awaited.filter { it.replaces == null }.map { it.points }
        val (width, height) = state.draft.size
        val points = spotStroke(path, radius, spots, strokes, width, height) ?: return say(SpotNotice.FULL)
        view = view.copy(size = size, copies = copies)
        val radius = radius
        view = view.copy(index = NOBODY, isByHand = false)
        await(points, radius)
    }

    /** Finds what spots are to show, until it is cancelled, once there are any in what [open] gives. */
    suspend fun search(open: () -> Finder) {
        val finder = lazy(open)
        try {
            snapshotFlow { view.rested?.let(::Look) ?: view.awaited.firstOrNull()?.let(::Find) }.collectLatest { task ->
                if (task == null) return@collectLatest
                val others = spots.filter { it != task.spot }
                val found = withContext(work) { task.runIn(finder.value, others) }
                // It would end what a finger is doing.
                snapshotFlow { state.isMoving }.first { !it }
                when (task) {
                    // An undo may have taken it away.
                    is Look -> say(noticeOf(found).takeIf { task.spot in spots })

                    is Find -> take(task.awaited, found)
                }
            }
        } finally {
            if (finder.isInitialized()) finder.value.close()
        }
    }

    private sealed interface Task {
        /** The one it is about, beside which the others are. */
        val spot: RetouchSpot?

        fun runIn(
            finder: Finder,
            others: List<RetouchSpot>,
        ): Found?
    }

    private data class Find(
        val awaited: AwaitedSpot,
    ) : Task {
        override val spot get() = awaited.replaces

        override fun runIn(
            finder: Finder,
            others: List<RetouchSpot>,
        ): Found? =
            awaited.run {
                patches?.let { finder.look(RetouchSpot(radius, copies, it), others) }
                    ?: finder.find(points, radius, others)
            }
    }

    /** Whether a source that was moved still fits. */
    private data class Look(
        override val spot: RetouchSpot,
    ) : Task {
        override fun runIn(
            finder: Finder,
            others: List<RetouchSpot>,
        ): Found? = finder.look(spot, others)
    }

    private fun noticeOf(found: Found?) = if (found == null || found.misfit >= POOR) SpotNotice.POOR else null

    private fun take(
        awaited: AwaitedSpot,
        found: Found?,
    ) {
        view = view.copy(awaited = view.awaited - awaited)
        val index = awaited.replaces?.let(spots::indexOf) ?: spots.size
        // An undo may have taken it away.
        if (index < 0) return
        if (found == null) return say(SpotNotice.NONE)
        val spot = RetouchSpot(awaited.radius, awaited.copies, found.pieces)
        val isNew = awaited.replaces == null
        val next = if (isNew) spots + spot else spots.mapIndexed { at, old -> if (at == index) spot else old }
        if (!state.draft.size.run { next.areValid(width, height) }) return say(SpotNotice.FULL)
        // Another may have been chosen meanwhile.
        if (isNew && (this.index == NOBODY || !view.isByHand)) {
            view = view.copy(index = index, isByHand = false)
        }
        state.retouch(next)
        say(noticeOf(found))
        // Its source can only be moved where it shows.
        if (notice != null) showMarks(true)
    }

    override val takesAll get() = true

    /** What a finger [at] a point of the screen takes hold of: the closest there is. */
    private fun gripAt(
        at: Offset,
        map: StageMap,
        near: Float,
    ): Grip {
        if (!hasMarks) return Grip.Photo
        val long = map.longAt(at)

        fun farFrom(
            points: List<Place>,
            radius: Double,
        ): Float {
            val far = distance(at, points.map(map::pointOf))
            return if (far < max((radius * long).toFloat(), near)) far else Float.MAX_VALUE
        }
        val grips = mutableListOf<Pair<Float, Grip>>()
        spot?.let { spot ->
            if (sourceMark != null) spot.sources.forEach { grips += farFrom(it, spot.radius) to Grip.Source(spot) }
            grips += farFrom(spot.stroke, spot.radius) to Grip.Chosen(spot)
        }
        marks.forEachIndexed { index, mark ->
            if (mark != null && index != this.index) grips += farFrom(listOf(mark.place), 0.0) to Grip.Mark(index)
        }
        return grips.minByOrNull { it.first }?.takeIf { it.first < Float.MAX_VALUE }?.second ?: Grip.Photo
    }

    private sealed interface Grip {
        data object Photo : Grip

        class Mark(
            val index: Int,
        ) : Grip

        class Chosen(
            val spot: RetouchSpot,
        ) : Grip

        class Source(
            val spot: RetouchSpot,
        ) : Grip
    }

    override fun strokeAt(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Stroke? =
        when (val grip = gripAt(at, map, reach.line)) {
            is Grip.Source -> SourceStroke(grip.spot, at, map)
            is Grip.Chosen -> SpotStroke(grip.spot, at, map)
            is Grip.Mark, Grip.Photo -> if (at in map) DrawStroke(at, map) else null
        }

    override fun tap(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Boolean {
        when (val grip = gripAt(at, map, reach.line)) {
            is Grip.Mark -> choose(grip.index)
            Grip.Photo -> if (at in map) set(at, map) else return false
            is Grip.Chosen, is Grip.Source -> Unit
        }
        return true
    }

    /** Sets a spot [at] a point, unless that is one already that waits for its patch, as after a double tap. */
    private fun set(
        at: Offset,
        map: StageMap,
    ) {
        val long = map.longAt(at)
        val isAwaited = awaited.any { distance(at, it.points.map(map::pointOf)) < it.radius * long }
        if (!isAwaited) add(listOf(map.placeAt(at)))
    }

    /** Moves what the chosen [spot] shows along with a finger that landed [at] a point, which is one step. */
    private inner class SourceStroke(
        private val spot: RetouchSpot,
        at: Offset,
        private val map: StageMap,
    ) : Stroke {
        private val before = state.trail to view
        private val from = map.placeAt(at)

        override fun begin(at: Offset) {
            keep()
            state.begin()
        }

        override fun move(
            to: Offset,
            isSure: Boolean,
        ) {
            // Another finger can undo the spot meanwhile.
            if (!state.isMoving) return cancel()
            finger = to
            spot.withSourceMoved(from.wayTo(map.placeAt(to)))?.let { state.show(exchanged(it)) }
        }

        override fun end() {
            finger = null
            if (!state.isMoving) return
            state.end()
            rest()
        }

        override fun cancel() {
            finger = null
            if (!state.isMoving) return
            val (trail, seen) = before
            state.takeBack(trail)
            view = seen
        }
    }

    /** Lays the chosen [spot] somewhere else, where it shows something else. */
    private inner class SpotStroke(
        private val spot: RetouchSpot,
        at: Offset,
        private val map: StageMap,
    ) : Stroke {
        private val from = map.placeAt(at)

        override fun begin(at: Offset) = keep()

        override fun move(
            to: Offset,
            isSure: Boolean,
        ) {
            finger = to
            moved = from.wayTo(map.placeAt(to)).takeIf { this@SpotTool.spot == spot }
        }

        override fun end() {
            val way = moved
            cancel()
            if (way != null) await((change?.points ?: spot.stroke).movedBy(way), radius, spot)
        }

        override fun cancel() {
            finger = null
            moved = null
        }
    }

    private inner class DrawStroke(
        at: Offset,
        private val map: StageMap,
    ) : Stroke {
        private var path = listOf(map.placeAt(at))

        override fun begin(at: Offset) = move(at, isSure = false)

        override fun move(
            to: Offset,
            isSure: Boolean,
        ) {
            path = path + map.placeAt(to)
            drawn = path
            finger = to
        }

        override fun end() {
            cancel()
            add(path)
        }

        override fun cancel() {
            finger = null
            drawn = emptyList()
        }
    }

    private fun List<Place>.movedBy(way: Place) =
        state.draft.size.let { (width, height) -> movedBy(way, width, height) }

    private fun RetouchSpot.withSourceMoved(way: Place) =
        state.draft.size.let { (width, height) -> withSourceMoved(way, width, height) }

    companion object {
        const val NOBODY = -1

        fun saver(state: EditorState): Saver<SpotTool, String> = viewSaver({ it.view }, { SpotTool(state, it) })
    }
}

/** Finds patches in this picture of all of a photo of the full [size]. */
internal fun Bitmap.toFinder(size: PhotoSize): Finder {
    val pixels = toPixels(SEARCHED)
    return Finder(pixels.bytes, pixels.width, pixels.height, size.width, size.height)
}

private fun Place.wayTo(other: Place) = Place(other.x - x, other.y - y)
