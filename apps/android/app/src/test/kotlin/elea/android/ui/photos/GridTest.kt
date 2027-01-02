package elea.android.ui.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GridTest {
    private val mixed =
        floatArrayOf(1.5f, 0.75f, 1f, 1.78f, 0.56f, 1.33f, 4f, 1.5f, 0.66f, 0.2f, 1f, 1.5f, 0.75f, 1.78f, 1.33f, 2f)

    private fun metrics(
        width: Int,
        columns: Int,
    ) = (0 until levelCount(width.toFloat())).map { gridMetrics(width, 1f, it) }.single { it.columns == columns }

    private fun grid(
        metrics: GridMetrics,
        vararg months: FloatArray,
    ): Grid {
        val ratios = months.flatMap { it.asIterable() }
        return gridLayout(months.map { it.size }, { ratios[it] }, metrics)
    }

    private fun squares(count: Int) = FloatArray(count) { 1f }

    private fun Grid.rows() =
        (0 until size)
            .groupBy { y(it) }
            .toSortedMap()
            .values
            .toList()

    private fun Grid.right(index: Int) = x(index) + width(index)

    @Test
    fun `offers the levels whose cells are still large enough to see`() {
        assertEquals(listOf(8, 6, 3), listOf(1570f, 358f, 100f).map(::levelCount))
        assertEquals(1, levelCount(1f))
    }

    @Test
    fun `opens at cells that suit the screen`() {
        fun columns(width: Int) = gridMetrics(width, 1f, defaultLevel(width.toFloat())).columns
        assertEquals(listOf(3, 8, 12), listOf(411, 1570, 2300).map(::columns))
    }

    @Test
    fun `sizes follow the density and gaps are whole pixels`() {
        val metrics = gridMetrics(1080, 2.625f, 1)
        assertEquals(8, metrics.gap)
        assertEquals(1080f, metrics.cell * 3 + 2 * 8, 0.01f)
        assertEquals(52 * 2.625f, metrics.headingHeight)
        assertEquals(1, gridMetrics(200, 0.4f, 5).gap)
    }

    @Test
    fun `justified rows fill the width in order without overlaps`() {
        val metrics = metrics(411, 3)
        val grid = grid(metrics, mixed + mixed + mixed)
        val rows = grid.rows()

        assertTrue(metrics.justified)
        assertEquals((0 until grid.size).toList(), rows.flatten())
        for ((row, next) in rows.zipWithNext()) {
            assertEquals(0f, grid.x(row.first()))
            for ((a, b) in row.zipWithNext()) assertEquals(grid.right(a) + metrics.gap, grid.x(b), 0.01f)
            assertEquals(411f, grid.right(row.last()), 0.05f)
            assertEquals(grid.y(row[0]) + grid.height(row[0]) + metrics.gap, grid.y(next[0]), 0.01)
        }
        assertEquals("the last row is not stretched", metrics.cell, grid.height(grid.size - 1))
    }

    @Test
    fun `a row breaks where its height comes nearer the target`() {
        val metrics = metrics(411, 3).copy(width = 1000f, cell = 200f, gap = 0)

        fun ends(vararg ratios: Float) = grid(metrics, ratios).rows().map { it.last() + 1 }
        assertEquals("before the tile that overflows", listOf(3, 4), ends(1.5f, 1.5f, 1.5f, 1.5f))
        assertEquals("after it", listOf(3, 4), ends(2f, 2f, 1.2f, 1f))
        assertEquals("filled exactly", listOf(5), ends(1f, 1f, 1f, 1f, 1f))
        val wide = grid(metrics.copy(width = 400f), floatArrayOf(1.8f, 2.5f))
        assertEquals("wider than a row", listOf(listOf(0), listOf(1)), wide.rows())
        assertEquals(160f, wide.height(1), 0.01f)
    }

    @Test
    fun `panoramas and long screenshots are cropped`() {
        val grid = grid(metrics(1570, 8), floatArrayOf(8f, 0.1f))
        assertEquals(2.5f, grid.width(0) / grid.height(0), 0.001f)
        assertEquals(0.5f, grid.width(1) / grid.height(1), 0.001f)
    }

    @Test
    fun `dense levels are square cells below a heading per month`() {
        val metrics = metrics(1000, 12)
        val grid = grid(metrics, squares(13), mixed.copyOf(2))
        val pitch = metrics.cell + metrics.gap
        val (june, may) = grid.months

        assertEquals(0.0, june.top, 0.0)
        assertEquals(metrics.headingHeight + 2.0 * pitch - metrics.gap, june.bottom, 0.01)
        assertEquals(june.bottom + metrics.monthGap, may.top, 0.01)
        assertEquals(may.rowsTop, grid.y(14), 0.0)
        assertEquals(pitch, grid.x(14), 0.01f)
        assertEquals(metrics.cell, grid.width(14))
        assertEquals(may.bottom, grid.height, 0.0)
    }

    @Test
    fun `the densest levels run on without headings`() {
        val metrics = metrics(1000, 28)
        val grid = grid(metrics, squares(30), squares(3))
        val pitch = metrics.cell + metrics.gap
        assertEquals(2 * pitch, grid.x(30), 0.01f)
        assertEquals(pitch.toDouble(), grid.months[1].top, 0.01)
        assertEquals(2.0 * pitch - metrics.gap, grid.height, 0.01)
        assertEquals(
            "a month that fills its last row",
            56,
            grid(metrics, squares(56), squares(1)).tileAt(1f, 2.0 * pitch + 1),
        )
    }

    @Test
    fun `an empty library takes no room and has no tiles to find`() {
        val grid = grid(metrics(411, 3))
        assertEquals(0.0, grid.height, 0.0)
        assertNull(grid.tileNear(5f, 5.0))
        assertNull(grid.tileAt(5f, 5.0))
        assertTrue(grid.tilesIn(0.0, 1000.0).isEmpty())
        assertTrue(grid.monthsIn(0.0, 1000.0).isEmpty())
    }

    @Test
    fun `finds the tiles and months in view`() {
        val metrics = metrics(411, 3)
        val grid = grid(metrics, *Array(40) { mixed })
        for (top in listOf(-50.0, 0.0, 1234.5, grid.height - 10)) {
            val bottom = top + 800
            val visible = (0 until grid.size).filter { grid.y(it) < bottom && grid.y(it) + grid.height(it) > top }
            val found = grid.tilesIn(top, bottom)
            assertTrue(found.first <= visible.first() && found.last == visible.last())
            assertTrue("only a few more", visible.first() - found.first < 12)
            val months = grid.months.indices.filter { grid.months[it].top < bottom && grid.months[it].bottom >= top }
            assertEquals(months, grid.monthsIn(top, bottom).toList())
        }
        assertEquals(listOf(0, 0, 1, 39), listOf(-5.0, 10.0, grid.months[1].top, 1e9).map(grid::monthAt))
        assertEquals(listOf(0, 0, 1), listOf(0, mixed.size - 1, mixed.size).map(grid::monthOf))
    }

    @Test
    fun `finds the tile at a point, or the nearest`() {
        val metrics = metrics(411, 3)
        val grid = grid(metrics, squares(5), squares(4))
        val middle = grid.y(3) + 10
        assertEquals(3, grid.tileAt(5f, middle))
        assertNull("beside the short last row", grid.tileAt(400f, middle))
        assertEquals(4, grid.tileNear(400f, middle))
        assertNull("on a heading", grid.tileAt(5f, 10.0))
        assertEquals(0, grid.tileNear(5f, 10.0))
        assertEquals(5, grid.tileNear(5f, grid.months[1].top))
        assertEquals("below everything", 8, grid.tileNear(5f, 1e9))
    }

    @Test
    fun `rows stay exact at the end of a large library`() {
        val metrics = gridMetrics(1440, 3.5f, 0)
        val grid = gridLayout(List(200) { 1000 }, { 1f }, metrics)
        assertTrue(grid.height > 1 shl 24)
        val last = grid.size - 1
        assertEquals(metrics.cell + metrics.gap, (grid.y(last) - grid.y(last - 2)).toFloat(), 0.001f)
        assertFalse(grid.tilesIn(grid.height - 1, grid.height).isEmpty())
    }
}
