package elea.android.ui.photos

import androidx.compose.animation.core.animate
import androidx.compose.foundation.MutatePriority
import androidx.compose.foundation.gestures.ScrollScope
import androidx.compose.foundation.gestures.ScrollableState
import androidx.compose.foundation.gestures.animateScrollBy
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableDoubleStateOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import elea.android.ui.theme.Motion
import elea.store.Timeline
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.ln
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.roundToInt
import kotlin.math.sign

/** The room for the grid, in pixels. Content scrolls under what floats over its [top] and [bottom]. */
internal data class Viewport(
    val width: Int = 0,
    val height: Int = 0,
    val density: Float = 1f,
    val fontScale: Float = 1f,
    val left: Int = 0,
    val right: Int = 0,
    val top: Int = 0,
    val bottom: Int = 0,
    /** How far down the bar reaches that is left of what floats over the top once the content is scrolled. */
    val bar: Int = 0,
) {
    val gridWidth: Int get() = width - left - right

    /** What the layout of the tiles depends on. */
    val lays: List<Any> get() = listOf(gridWidth, density, fontScale)
}

/** A place in the timeline that outlasts new assets, another width and the end of the process. */
internal data class Position(
    /** The asset at the top, or null at the very top, where new assets push the others down. */
    val key: Long? = null,
    /** What the timeline sorts it by, to find its place once it is gone. */
    val order: Long = 0,
    /** How far the top is down the tile, as a share of its height. */
    val shift: Float = 0f,
    /** How many levels denser the grid is than it opens. */
    val zoom: Int = 0,
)

/** The grid as it lies on the screen: in one layout, or on the way from one to another. */
internal class Stage(
    val from: Grid,
    private val fromScroll: Double,
    val to: Grid,
    private val toScroll: Double,
    /** How far it is on the way, from 0 to 1. */
    val share: Float,
    val viewport: Viewport,
) {
    val moving: Boolean get() = from !== to

    /** Where the top of the screen is in the content, also between two layouts. */
    val scroll: Double get() = fromScroll + (toScroll - fromScroll) * share

    /** The tiles that may be on the screen, and [reach] pixels above and below it. */
    fun tiles(
        above: Float = 0f,
        below: Float = 0f,
    ): IntRange {
        val first = from.tilesIn(fromScroll - above, fromScroll + viewport.height + below)
        if (!moving) return first
        val second = to.tilesIn(toScroll - above, toScroll + viewport.height + below)
        return min(first.first, second.first)..max(first.last, second.last)
    }

    /** Where the tile is on the screen. At rest its edges are whole pixels, and so is every gap. */
    fun rectOf(index: Int): Rect {
        val rect = rectOf(from, fromScroll, index)
        if (!moving) return rect
        val target = rectOf(to, toScroll, index)
        return Rect(
            mix(rect.left, target.left),
            mix(rect.top, target.top),
            mix(rect.right, target.right),
            mix(rect.bottom, target.bottom),
        )
    }

    private fun rectOf(
        grid: Grid,
        scroll: Double,
        index: Int,
    ): Rect {
        val x = viewport.left + grid.x(index)
        val y = (grid.y(index) - scroll).toFloat()
        val gap = grid.metrics.gap
        return Rect(
            x.roundToInt().toFloat(),
            y.roundToInt().toFloat(),
            (x + grid.width(index) + gap).roundToInt().toFloat() - gap,
            (y + grid.height(index) + gap).roundToInt().toFloat() - gap,
        )
    }

    private fun mix(
        a: Float,
        b: Float,
    ) = a + (b - a) * share

    /** The months whose headings may be on the screen; none at levels without. */
    fun headings(): IntRange {
        val first = headings(from, fromScroll)
        if (!moving) return first
        val second = headings(to, toScroll)
        return when {
            first.isEmpty() -> second
            second.isEmpty() -> first
            else -> min(first.first, second.first)..max(first.last, second.last)
        }
    }

    private fun headings(
        grid: Grid,
        scroll: Double,
    ) = if (grid.metrics.sections) grid.monthsIn(scroll, scroll + viewport.height) else IntRange.EMPTY

    /** The top of a month's heading on the screen. */
    fun headingTop(month: Int): Float {
        val start = (from.months[month].top - fromScroll).toFloat()
        return if (moving) mix(start, (to.months[month].top - toScroll).toFloat()) else start
    }

    /** How visible headings are: they fade on the way to a level without. */
    fun headingAlpha(): Float =
        when {
            from.metrics.sections && to.metrics.sections -> 1f
            from.metrics.sections -> 1 - share
            to.metrics.sections -> share
            else -> 0f
        }

    /** The width of a square cell. */
    fun cell(): Float = mix(from.metrics.cell, to.metrics.cell)
}

/** Scrolls and zooms the grid of a timeline. Everything it knows of the photos is their shapes, dates and months. */
@Stable
internal class GridState(
    position: Position = Position(),
) : ScrollableState {
    var timeline: Timeline? by mutableStateOf(null)
        private set
    var viewport by mutableStateOf(Viewport())
        private set

    /** Pixels from the top of the content, which begins below what floats over the top. */
    private var scroll by mutableDoubleStateOf(0.0)

    /** The level, with a fraction on the way to another. */
    private var zoom by mutableFloatStateOf(0f)

    /** What the fingers hold while the level changes. */
    private var morph: Morph? by mutableStateOf(null)

    /**
     * The place to be at, until the user moves on. Kept rather than read off the screen each time, or it would creep
     * up with every new layout, whose rows begin with other photos.
     */
    private var anchor: Position? = position

    /** The layouts of the timeline by level, made when they are needed. */
    private var grids = HashMap<Int, Grid>()

    /** [share] of the height of the tile [index] is held at [screenY]. */
    private data class Morph(
        val index: Int,
        val share: Double,
        val screenY: Float,
        /** The level the fingers began at. */
        val began: Int,
    )

    private val widthDp get() = viewport.gridWidth / viewport.density
    val levels: Int get() = levelCount(widthDp)

    /** The level shown, or the nearest while it changes. */
    val level: Int get() = zoom.roundToInt()

    /** Whether photos fly past too fast to ask the server for them. */
    var fast by mutableStateOf(false)
        private set

    /** Whether the user last went down the timeline. */
    var onwards = true
        private set
    private var movedAt = 0L

    private fun gridAt(level: Int): Grid? {
        val timeline = timeline ?: return null
        if (viewport.gridWidth <= 0) return null
        return grids.getOrPut(level) { layout(timeline, viewport, level) }
    }

    private fun layout(
        timeline: Timeline,
        viewport: Viewport,
        level: Int,
    ) = gridLayout(
        if (timeline.isRanked) listOf(timeline.size) else timeline.months.map { it.count },
        timeline::ratio,
        gridMetrics(viewport.gridWidth, viewport.density, level, viewport.fontScale, months = !timeline.isRanked),
    )

    /** What to draw; null until there is something. */
    fun stage(): Stage? {
        val lower = zoom.toInt()
        val from = gridAt(lower) ?: return null
        val share = zoom - lower
        val to = if (share > 0) gridAt(lower + 1) ?: from else from
        return Stage(from, scrollOf(from) - viewport.top, to, scrollOf(to) - viewport.top, share, viewport)
    }

    /** Where a layout is scrolled to; while the level changes, so that what the fingers hold stays below them. */
    private fun scrollOf(grid: Grid): Double {
        val morph = morph ?: return scroll
        val held = grid.y(morph.index) + morph.share * grid.height(morph.index)
        return (held + viewport.top - morph.screenY).coerceIn(0.0, maxScroll(grid))
    }

    private fun maxScroll(grid: Grid): Double =
        (grid.height + viewport.top + viewport.bottom - viewport.height).coerceAtLeast(0.0)

    /**
     * Gives the grid its room; the same photos stay at the top. What grows above them pushes them down only at the very
     * top, or it would move photos that someone looks at.
     */
    fun resize(viewport: Viewport) {
        if (viewport == this.viewport) return
        val position = position()
        val keepsLayout = viewport.lays == this.viewport.lays
        val grown = viewport.top - this.viewport.top
        this.viewport = viewport
        if (keepsLayout) {
            val grid = gridAt(level) ?: return
            if (scroll > 0 && grown != 0) {
                scroll += grown
                anchor = null
            }
            scroll = scroll.coerceIn(0.0, maxScroll(grid))
        } else {
            grids = HashMap()
            restore(position)
        }
    }

    /**
     * Shows another state of the timeline; the same photos stay at the top. [along] is done right before, for what has
     * to change in the same frame.
     */
    suspend fun show(
        timeline: Timeline,
        along: () -> Unit = {},
    ) {
        if (timeline === this.timeline) return along()
        val viewport = viewport
        val level = level
        // The first one at once, so that no empty frame comes before it.
        if (this.timeline == null || viewport.gridWidth <= 0) {
            along()
            return place(timeline)
        }
        val grid = withContext(Dispatchers.Default) { layout(timeline, viewport, level) }
        // The fingers hold a tile by its index, which means another photo in another timeline.
        snapshotFlow { morph }.first { it == null }
        along()
        place(timeline, if (viewport.lays == this.viewport.lays) mapOf(level to grid) else emptyMap())
    }

    /** Shows [timeline] now, with the [layouts] of it that are there already. */
    fun place(
        timeline: Timeline,
        layouts: Map<Int, Grid> = emptyMap(),
    ) {
        val position = position()
        this.timeline = timeline
        grids = HashMap(layouts)
        restore(position)
    }

    /** Lays out the levels next to the one shown, which is too much work for a frame of a pinch. */
    suspend fun prepare() {
        val timeline = timeline ?: return
        val viewport = viewport
        if (viewport.gridWidth <= 0) return
        for (next in listOf(level + 1, level - 1)) {
            if (next !in 0 until levels || next in grids) continue
            val grid = withContext(Dispatchers.Default) { layout(timeline, viewport, next) }
            if (timeline !== this.timeline || viewport.lays != this.viewport.lays) return
            grids[next] = grid
        }
    }

    /** The place shown now. */
    fun position(): Position {
        anchor?.let { return it }
        val zoom = level - defaultLevel(widthDp)
        val timeline = timeline
        val grid = gridAt(level)
        val scroll = grid?.let(::scrollOf) ?: 0.0
        if (timeline == null || grid == null || scroll <= 0) return Position(zoom = zoom)
        val index = grid.tilesIn(scroll, scroll + viewport.height).firstOrNull { grid.y(it) + grid.height(it) > scroll }
        if (index == null) return Position(zoom = zoom)
        val shift = (scroll - grid.y(index)) / grid.height(index)
        return Position(timeline.key(index), timeline.order(index), shift.toFloat(), zoom)
    }

    private fun restore(position: Position) {
        anchor = position
        val timeline = timeline ?: return
        if (viewport.gridWidth <= 0) return
        morph = null
        zoom = (defaultLevel(widthDp) + position.zoom).coerceIn(0, levels - 1).toFloat()
        val grid = gridAt(level) ?: return
        val index = position.key?.let { timeline.indexNear(it, position.order) }
        scroll =
            if (index ==
                null
            ) {
                0.0
            } else {
                (grid.y(index) + position.shift * grid.height(index)).coerceIn(0.0, maxScroll(grid))
            }
    }

    // Scrolling

    private val scrollable = ScrollableState(::scrollBy)

    override val isScrollInProgress: Boolean get() = scrollable.isScrollInProgress

    override val canScrollForward: Boolean get() = gridAt(level)?.let { scroll < maxScroll(it) } ?: false

    override val canScrollBackward: Boolean get() = scroll > 0

    override fun dispatchRawDelta(delta: Float): Float = scrollable.dispatchRawDelta(delta)

    override suspend fun scroll(
        scrollPriority: MutatePriority,
        block: suspend ScrollScope.() -> Unit,
    ) = scrollable.scroll(scrollPriority, block)

    /** Scrolls on by [delta] pixels as far as there is content; says how far it was. */
    fun scrollBy(delta: Float): Float {
        val grid = gridAt(level)
        if (grid == null || morph != null) return 0f
        return moveTo(grid, scroll + delta)
    }

    private fun moveTo(
        grid: Grid,
        target: Double,
    ): Float {
        val before = scroll
        scroll = target.coerceIn(0.0, maxScroll(grid))
        val moved = (scroll - before).toFloat()
        val now = System.nanoTime()
        val seconds = (now - movedAt) / 1e9f
        movedAt = now
        if (moved != 0f) {
            anchor = null
            onwards = moved > 0
        }
        fast = seconds < PAUSE && abs(moved) > FAST * viewport.height * seconds
        return moved
    }

    /** How far the content is scrolled, in pixels from its top. */
    val offset: Int
        get() {
            if (morph == null) return scroll.roundToInt()
            val stage = stage() ?: return 0
            return (stage.scroll + viewport.top).roundToInt()
        }

    /** How far down the screen the photos are covered, by what floats over the top or, once that is scrolled, the bar. */
    val covered: Int get() = max(viewport.bar, viewport.top - offset)

    /** How far down the timeline it is, from 0 to 1. */
    val progress: Float
        get() {
            val end = gridAt(level)?.let(::maxScroll) ?: 0.0
            return if (end > 0) (scroll / end).toFloat() else 0f
        }

    /** Goes to where [progress] says. */
    fun jumpTo(progress: Float) {
        val grid = gridAt(level) ?: return
        if (morph == null) moveTo(grid, progress.toDouble() * maxScroll(grid))
    }

    /** The [progress] at which a month begins right below the bar. */
    fun progressOf(month: Int): Float {
        val grid = gridAt(level) ?: return 0f
        val end = maxScroll(grid)
        val target = grid.months[month].top + viewport.top - viewport.bar
        return if (end > 0 && month > 0) (target / end).coerceIn(0.0, 1.0).toFloat() else 0f
    }

    /**
     * The indices of the months in view, beginning with the one right below the bar; only that one where headings name
     * the others. Null without photos, and where they are in another order than that of time.
     */
    val monthsInView: IntRange?
        get() {
            if (timeline?.isRanked == true) return null
            val grid = gridAt(level) ?: return null
            if (grid.months.isEmpty()) return null
            val y = scrollOf(grid) - viewport.top
            // A pixel more, for a heading that touches the bar but for rounding.
            val first = grid.monthAt(y + viewport.bar + 1)
            if (grid.metrics.sections) return first..first
            return first..max(first, grid.monthAt(y + viewport.height - viewport.bottom))
        }

    /** The index of the month right below the bar; null like [monthsInView]. */
    val month: Int? get() = monthsInView?.first

    suspend fun scrollToTop() {
        val near = 2.0 * viewport.height
        anchor = null
        if (scroll > near) scroll = near
        animateScrollBy(-near.toFloat())
    }

    /** The first tile below the bar that is in view, as far as it can be; null before there are any. */
    val firstInView: Int?
        get() {
            val stage = stage() ?: return null
            val tiles = stage.tiles()
            return tiles.firstOrNull { stage.rectOf(it).bottom > covered } ?: tiles.firstOrNull()
        }

    /** Scrolls to the tile unless all of it is in view. */
    fun reveal(index: Int) {
        val grid = gridAt(level) ?: return
        val top = grid.y(index) + viewport.top
        val bottom = top + grid.height(index)
        val end = viewport.height - viewport.bottom
        if (top >= scroll + covered && bottom <= scroll + end) return
        anchor = null
        scroll = ((top + bottom - viewport.bar - end) / 2).coerceIn(0.0, maxScroll(grid))
    }

    /** The tile at a point on the screen. */
    fun tileAt(point: Offset): Int? = at(point, Grid::tileAt)

    /** The tile at a point on the screen or the one nearest to it. */
    fun tileNear(point: Offset): Int? = at(point, Grid::tileNear)

    /** The month whose heading is at a point on the screen. */
    fun headingAt(point: Offset): Int? {
        val grid = gridAt(level) ?: return null
        if (!grid.metrics.sections || grid.months.isEmpty()) return null
        val y = scrollOf(grid) - viewport.top + point.y
        return grid.monthAt(y).takeIf { y >= grid.months[it].top && y < grid.months[it].rowsTop }
    }

    private inline fun at(
        point: Offset,
        find: Grid.(Float, Double) -> Int?,
    ): Int? {
        val grid = gridAt(level) ?: return null
        return grid.find(point.x - viewport.left, scrollOf(grid) - viewport.top + point.y)
    }

    // Zooming

    /** Makes the photos [factor] times as large, holding the tile at [centre], which itself moves by [pan]. */
    fun pinch(
        centre: Offset,
        pan: Float,
        factor: Float,
    ) {
        val held = morph ?: hold(centre) ?: return
        anchor = null
        morph = held.copy(screenY = held.screenY + pan)
        zoom = levelOf(cellAt(zoom) * factor)
    }

    private fun hold(centre: Offset): Morph? {
        val grid = gridAt(level) ?: return null
        val index = tileNear(centre) ?: return null
        val y = scroll - viewport.top + centre.y
        return Morph(index, (y - grid.y(index)) / grid.height(index), centre.y, level)
    }

    private fun cellOf(level: Int) = gridMetrics(viewport.gridWidth, viewport.density, level, viewport.fontScale).cell

    /** The size of a cell between levels, which grows evenly to the eye. */
    private fun cellAt(zoom: Float): Float {
        val lower = zoom.toInt()
        val share = zoom - lower
        val cell = cellOf(lower)
        return if (share == 0f) cell else cell * (cellOf(lower + 1) / cell).pow(share)
    }

    private fun levelOf(cell: Float): Float {
        if (cell >= cellOf(0)) return 0f
        for (level in 1 until levels) {
            val here = cellOf(level)
            if (cell < here) continue
            val above = cellOf(level - 1)
            return level - 1 + ln(cell / above) / ln(here / above)
        }
        return levels - 1f
    }

    /** Lets go of what the fingers held: the grid comes to rest at a level, the next one if they went far enough. */
    suspend fun settle() {
        val began = morph?.began ?: return
        val way = zoom - began
        rest(began + (sign(way) * ceil(abs(way) - ENOUGH)).toInt())
    }

    /** Goes [steps] levels denser, holding the middle of the screen. */
    suspend fun zoomBy(steps: Int) {
        val target = (level + steps).coerceIn(0, levels - 1)
        if (target == level || morph != null) return
        morph = hold(Offset(viewport.width / 2f, viewport.height / 2f)) ?: return
        anchor = null
        rest(target)
    }

    private suspend fun rest(level: Int) {
        animate(zoom, level.toFloat(), animationSpec = Motion.control()) { value, _ ->
            if (morph != null) zoom = value
        }
        if (morph == null) return
        zoom = level.toFloat()
        gridAt(level)?.let { scroll = scrollOf(it) }
        morph = null
    }

    companion object {
        val Saver: Saver<GridState, Any> =
            listSaver(
                save = { state -> state.position().run { listOf(key, order, shift, zoom) } },
                restore = { (key, order, shift, zoom) ->
                    GridState(Position(key as Long?, order as Long, shift as Float, zoom as Int))
                },
            )

        /** The share of a level the fingers must go for the next one. */
        private const val ENOUGH = 0.25f

        /** Screens per second at which photos fly past. */
        private const val FAST = 3f

        /** Seconds without a movement after which the next one says nothing about speed. */
        private const val PAUSE = 0.1f
    }
}

/** The asset with this key, or what is in its place once it is gone; null without any assets. */
internal fun Timeline.indexNear(
    key: Long,
    order: Long,
): Int? {
    val index = indexOf(key)
    if (index >= 0) return index
    var low = 0
    var high = size
    while (low < high) {
        val middle = (low + high) ushr 1
        val comesBefore = if (oldestFirst) order(middle) < order else order(middle) > order
        if (comesBefore) low = middle + 1 else high = middle
    }
    return if (size == 0) null else low.coerceAtMost(size - 1)
}
