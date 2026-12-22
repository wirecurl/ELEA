package elea.android.ui.photos

import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.roundToInt

/** Columns of the zoom levels, from the largest tiles to the densest overview. The web app has the same. */
private val LEVELS = intArrayOf(2, 3, 5, 8, 12, 18, 28, 44)

/** Up to this many columns each month is laid out in justified rows, its photos in their own shapes. */
private const val JUSTIFIED_UP_TO = 8

/** Cells at least this wide make justified rows at any level, as on a wide screen that opens at 12 columns. */
private const val JUSTIFIED_FROM_CELL = 150f

/** Denser levels show the library as one grid without month headings. */
private const val SECTIONS_UP_TO = 18

/** A level is offered only while its cells are at least this wide. */
private const val MIN_CELL = 12f

/** Below this width the grid is laid out for a phone. */
private const val NARROW = 640f

/** The space between photos at roomy levels; denser levels leave a hairline. */
private const val ROOMY_GAP = 3f
private const val DENSE_GAP = 1f

/** Tiles show at most this much wider or taller than square; the thumbnail is cropped to fit. */
private const val MIN_ASPECT = 0.5f
private const val MAX_ASPECT = 2.5f

private fun cellOf(
    width: Float,
    columns: Int,
    gap: Float,
) = (width - gap * (columns - 1)) / columns

private fun isRoomy(
    width: Float,
    columns: Int,
) = columns <= JUSTIFIED_UP_TO || cellOf(width, columns, ROOMY_GAP) >= JUSTIFIED_FROM_CELL

private fun levelCell(
    width: Float,
    level: Int,
): Float {
    val columns = LEVELS[level]
    return cellOf(width, columns, if (isRoomy(width, columns)) ROOMY_GAP else DENSE_GAP)
}

/** How many zoom levels a grid [width] dp wide offers; the densest ones would leave cells too small to see. */
internal fun levelCount(width: Float): Int =
    1 + (1 until LEVELS.size).takeWhile { levelCell(width, it) >= MIN_CELL }.count()

/** The level a grid [width] dp wide opens at: cells of about 110 dp on a phone and 190 on larger screens. */
internal fun defaultLevel(width: Float): Int {
    val target = if (width < NARROW) 110f else 190f
    return (0 until levelCount(width)).minBy { abs(levelCell(width, it) - target) }
}

/** Sizes of the grid at one width and zoom level, in pixels. */
internal data class GridMetrics(
    val width: Float,
    val columns: Int,
    /** The side of a square cell; the height justified rows aim for. */
    val cell: Float,
    /** Whole pixels, so that every gap looks the same. */
    val gap: Int,
    /** Whether months are laid out in justified rows; denser levels are square cells. */
    val justified: Boolean,
    /** Whether months have headings; the densest levels run on without them. */
    val sections: Boolean,
    /** A month's heading, above its photos. */
    val headingHeight: Float,
    /** The space between the last photos of a month and the next heading. */
    val monthGap: Float,
)

/**
 * The sizes for a grid [width] pixels wide on a screen of [density]; headings have room for larger text. Without
 * [months] nothing divides the photos.
 */
internal fun gridMetrics(
    width: Int,
    density: Float,
    level: Int,
    fontScale: Float = 1f,
    months: Boolean = true,
): GridMetrics {
    val dp = width / density
    val columns = LEVELS[level]
    val roomy = isRoomy(dp, columns)
    val gap = ((if (roomy) ROOMY_GAP else DENSE_GAP) * density).roundToInt().coerceAtLeast(1)
    val spacious = columns <= SECTIONS_UP_TO
    val narrow = dp < NARROW
    return GridMetrics(
        width = width.toFloat(),
        columns = columns,
        cell = max(1f, cellOf(width.toFloat(), columns, gap.toFloat())),
        gap = gap,
        justified = spacious && roomy,
        sections = spacious && months,
        headingHeight = if (months) (if (narrow) 52f else 68f) * density * max(1f, fontScale) else 0f,
        monthGap = (if (narrow) 16f else 24f) * density,
    )
}

/** Where a month sits in the grid: [count] tiles from index [first] on. */
internal data class GridMonth(
    val first: Int,
    val count: Int,
    /** The top of its heading, or of its first photos without headings. */
    val top: Double,
    /** The top of its first photos. */
    val rowsTop: Double,
    /** The bottom of its last photos. */
    val bottom: Double,
)

/**
 * Where every asset sits at one width and zoom level, from the aspect ratios alone, so nothing moves as images load.
 * Heights are doubles: a float has no whole pixels left at the end of a large library.
 */
internal class Grid(
    val metrics: GridMetrics,
    val months: List<GridMonth>,
    val height: Double,
    /** The height of the tallest row. */
    private val tallest: Float,
    private val xs: FloatArray,
    private val ys: DoubleArray,
    private val widths: FloatArray,
    private val heights: FloatArray,
) {
    val size: Int get() = xs.size

    fun x(index: Int): Float = xs[index]

    fun y(index: Int): Double = ys[index]

    fun width(index: Int): Float = widths[index]

    fun height(index: Int): Float = heights[index]

    /** The first tile that starts at or below [y]; tiles start in reading order, so their tops only grow. */
    private fun firstStartingAt(y: Double) = firstWhere(size) { ys[it] >= y }

    /** The tiles that reach into [top] to [bottom], with a few around them. */
    fun tilesIn(
        top: Double,
        bottom: Double,
    ): IntRange {
        val from = firstStartingAt(top - tallest)
        return from until max(from, firstStartingAt(bottom))
    }

    /** The months that reach into [top] to [bottom]. */
    fun monthsIn(
        top: Double,
        bottom: Double,
    ): IntRange {
        val from = firstWhere(months.size) { months[it].bottom >= top }
        return from until max(from, firstWhere(months.size) { months[it].top >= bottom })
    }

    /** The month whose heading or photos are at [y], or the nearest above; the first one above all. */
    fun monthAt(y: Double): Int = (firstWhere(months.size) { months[it].top > y } - 1).coerceAtLeast(0)

    /** The month of the tile at [index]. */
    fun monthOf(index: Int): Int = firstWhere(months.size) { months[it].first > index } - 1

    /** The tile at a point, or null beside them. */
    fun tileAt(
        x: Float,
        y: Double,
    ): Int? = tilesIn(y, y + 1).firstOrNull { covers(it, x, y) }

    /** The tile at a point or the one nearest to it; null only without any. */
    fun tileNear(
        x: Float,
        y: Double,
    ): Int? {
        if (size == 0) return null
        val across = tilesIn(y, y + 1).filter { ys[it] <= y && y <= ys[it] + heights[it] }
        // Over a heading or a gap: the nearest tile below, else the last one above.
        return across.minByOrNull { maxOf(xs[it] - x, x - xs[it] - widths[it], 0f) }
            ?: firstStartingAt(y).coerceAtMost(size - 1)
    }

    private fun covers(
        index: Int,
        x: Float,
        y: Double,
    ) = x >= xs[index] && x < xs[index] + widths[index] && y >= ys[index] && y < ys[index] + heights[index]
}

/** The first index below [size] for which [reached] is true, given that it stays true from there on; else [size]. */
private inline fun firstWhere(
    size: Int,
    reached: (Int) -> Boolean,
): Int {
    var low = 0
    var high = size
    while (low < high) {
        val middle = (low + high) ushr 1
        if (reached(middle)) high = middle else low = middle + 1
    }
    return low
}

/** Lays out months of [counts] assets each, whose shapes [ratioOf] tells as width over height. */
internal fun gridLayout(
    counts: List<Int>,
    ratioOf: (Int) -> Float,
    metrics: GridMetrics,
): Grid = GridBuilder(counts.sum(), ratioOf, metrics).build(counts)

private class GridBuilder(
    total: Int,
    private val ratioOf: (Int) -> Float,
    private val metrics: GridMetrics,
) {
    private val xs = FloatArray(total)
    private val ys = DoubleArray(total)
    private val widths = FloatArray(total)
    private val heights = FloatArray(total)
    private var tallest = metrics.cell
    private val pitch = metrics.cell + metrics.gap

    fun build(counts: List<Int>): Grid {
        val months = ArrayList<GridMonth>(counts.size)
        var bottom = 0.0
        var first = 0
        val sectioned = metrics.sections || metrics.justified
        for (count in counts) {
            val month = if (sectioned) section(months.lastOrNull(), first, count) else run(first, count)
            months += month
            bottom = month.bottom
            first += count
        }
        return Grid(metrics, months, bottom, tallest, xs, ys, widths, heights)
    }

    private fun section(
        above: GridMonth?,
        first: Int,
        count: Int,
    ): GridMonth {
        val top = if (above == null) 0.0 else above.bottom + metrics.monthGap
        val rowsTop = top + metrics.headingHeight
        val bottom =
            if (metrics.justified) {
                placeJustified(first, count, rowsTop)
            } else {
                placeCells(
                    first,
                    count,
                    0,
                    rowsTop,
                )
            }
        return GridMonth(first, count, top, rowsTop, bottom)
    }

    /** Without headings the months run on in one grid, each starting in the cell after the last one's. */
    private fun run(
        first: Int,
        count: Int,
    ): GridMonth {
        val top = first / metrics.columns * pitch.toDouble()
        return GridMonth(first, count, top, top, placeCells(first, count, first, 0.0))
    }

    /** Places tiles in square cells from cell [slot] on, counting rows from [top]; returns their bottom. */
    private fun placeCells(
        first: Int,
        count: Int,
        slot: Int,
        top: Double,
    ): Double {
        for (local in 0 until count) {
            val at = slot + local
            place(
                first + local,
                at % metrics.columns * pitch,
                top + at / metrics.columns * pitch.toDouble(),
                metrics.cell,
                metrics.cell,
            )
        }
        val rows = ceil((slot + count) / metrics.columns.toDouble())
        return top + max(0.0, rows * pitch - metrics.gap)
    }

    /**
     * Breaks tiles into rows that fill the width at about the height of a cell. A row breaks before or after the tile
     * that makes it overflow, whichever leaves its height nearer to that, and is then scaled to the width. The last
     * row keeps the height instead of being stretched. Returns the bottom.
     */
    private fun placeJustified(
        first: Int,
        count: Int,
        top: Double,
    ): Double {
        val target = metrics.cell
        val end = first + count
        var y = top
        var start = first
        var sum = 0f

        fun finish(
            until: Int,
            height: Float,
        ) {
            var x = 0f
            for (index in start until until) {
                val width = aspectOf(index) * height
                place(index, x, y, width, height)
                x += width + metrics.gap
            }
            tallest = max(tallest, height)
            y += height + metrics.gap
            start = until
        }

        for (index in first until end) {
            val aspect = aspectOf(index)
            sum += aspect
            if (sum * target + (index - start) * metrics.gap < metrics.width) continue
            val with = filling(index + 1 - start, sum)
            val without = if (index > start) filling(index - start, sum - aspect) else Float.POSITIVE_INFINITY
            // Nearer as a ratio: without / target < target / with.
            if (without * with < target * target) {
                finish(index, without)
                sum = aspect
                if (aspect * target < metrics.width) continue
            }
            finish(index + 1, filling(index + 1 - start, sum))
            sum = 0f
        }
        if (start < end) finish(end, target)
        return if (count == 0) top else y - metrics.gap
    }

    /** The height at which [count] tiles whose aspects add up to [aspects] fill the width. */
    private fun filling(
        count: Int,
        aspects: Float,
    ) = (metrics.width - (count - 1) * metrics.gap) / aspects

    private fun aspectOf(index: Int) = ratioOf(index).coerceIn(MIN_ASPECT, MAX_ASPECT)

    private fun place(
        index: Int,
        x: Float,
        y: Double,
        width: Float,
        height: Float,
    ) {
        xs[index] = x
        ys[index] = y
        widths[index] = width
        heights[index] = height
    }
}
