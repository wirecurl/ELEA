package elea.android.ui.photos

import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.ui.geometry.Offset
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDate

class GridStateTest {
    private val phone = Viewport(width = 411, height = 900, top = 50, bottom = 80, bar = 20)
    private val turned = Viewport(width = 900, height = 411, top = 30, bottom = 20)
    private val photos = daily(1000L downTo 1L)

    private fun state(position: Position = Position()) =
        GridState(position).apply {
            resize(phone)
            place(timelineOf(*photos))
        }

    /** The key of the photo at the top, and how far down the screen it begins. */
    private fun GridState.top(): Pair<Long?, Float> {
        val position = position()
        val index = position.key?.let { checkNotNull(timeline).indexOf(it) } ?: return null to 0f
        return position.key to checkNotNull(stage()).rectOf(index).top
    }

    @Test
    fun `begins at the top, below what floats there`() {
        val state = state()
        val stage = checkNotNull(state.stage())
        assertEquals(50f, stage.headingTop(0))
        assertEquals(50f + 52, stage.rectOf(0).top)
        assertFalse(state.canScrollBackward)
        assertTrue(state.canScrollForward)
        assertEquals(0, state.month)
    }

    @Test
    fun `scrolls to either end and no further`() {
        val state = state()
        assertEquals(0f, state.scrollBy(-10f))
        assertEquals(100f, state.scrollBy(100f))
        assertEquals(-100f, state.scrollBy(-500f))
        state.scrollBy(1e7f)
        assertFalse(state.canScrollForward)
        assertEquals("above what floats at the bottom", 900f - 80, checkNotNull(state.stage()).rectOf(999).bottom, 1f)
        assertEquals(1f, state.progress)
    }

    @Test
    fun `results of a search lie in their order, without months`() {
        val ranked = timelineOf(*photos, ranks = IntArray(photos.size) { it })
        val state =
            GridState().apply {
                resize(phone)
                place(ranked)
            }
        val stage = checkNotNull(state.stage())
        assertEquals(50f, stage.rectOf(0).top)
        assertTrue(stage.headings().isEmpty())
        assertNull(state.headingAt(Offset(10f, 60f)))
        assertNull(state.monthsInView)
        state.reveal(999)
        assertNull(state.monthsInView)
        assertEquals(999, checkNotNull(state.stage()).tiles().last)
    }

    @Test
    fun `finds the place of a result that is gone by its rank`() {
        // Their dates say nothing of the order.
        val left = arrayOf(5L, 1L, 9L).map { it to LocalDate.of(2020, 1, it.toInt()) }.toTypedArray()
        val ranked = timelineOf(*left, ranks = intArrayOf(0, 3, 4))
        assertEquals(1, ranked.indexNear(7L, order = -2L))
        assertEquals(1, ranked.indexNear(1L, order = -2L))
        assertEquals(2, ranked.indexNear(7L, order = -8L))
    }

    @Test
    fun `fewer photos than fit do not scroll`() {
        val state = GridState()
        state.resize(phone)
        state.place(timelineOf(*daily(listOf(1L, 2L))))
        assertFalse(state.canScrollForward)
        assertEquals(0f, state.scrollBy(100f))
        assertEquals(0f, state.progress)
        state.jumpTo(1f)
        assertEquals(0f, state.progress)
    }

    @Test
    fun `the photo at the top stays when others arrive above it`() =
        runTest {
            val state = state()
            state.scrollBy(5000f)
            val before = state.top()

            state.show(timelineOf(*daily(1010L downTo 1L)))

            assertEquals(before.first, state.top().first)
            assertEquals(before.second, state.top().second, 1f)
            state.show(timelineOf(*daily(1011L downTo 1L)))
            assertEquals("nor does it creep up", before.first, state.top().first)
        }

    @Test
    fun `at the very top, new photos show`() =
        runTest {
            val state = state()
            state.show(timelineOf(*daily(1010L downTo 1L)))
            assertNull(state.position().key)
            assertEquals(1010L, checkNotNull(state.timeline).key(checkNotNull(state.tileAt(Offset(5f, 110f)))))
        }

    @Test
    fun `a photo that is gone leaves its place in time`() =
        runTest {
            val state = state()
            state.scrollBy(5000f)
            val top = checkNotNull(state.position().key)

            state.show(timelineOf(*photos.filter { it.first !in top - 5..top }.toTypedArray()))

            val next = checkNotNull(state.stage()).rectOf(checkNotNull(state.timeline).indexOf(top - 6))
            assertTrue("$next is at the top", next.top <= 50 && next.bottom > 50)
            state.show(timelineOf(1L to LocalDate.of(2030, 1, 1)))
            assertEquals("only newer ones are left", 0f, state.progress)
            state.show(timelineOf())
            assertNull(state.month)
        }

    @Test
    fun `finds the place in time of a photo that is gone, in either order`() {
        val days = daily(1L..5L)
        val gone = days[2]
        val left = days.filter { it != gone }
        val at = gone.second.toEpochMillis()
        assertEquals(2, timelineOf(*left.toTypedArray()).indexNear(gone.first, at))
        val album = timelineOf(*left.reversed().toTypedArray(), oldestFirst = true)
        assertEquals(2, album.indexNear(gone.first, at))
        assertEquals("the oldest", 0, album.indexNear(99, at - 10L * 86_400_000))
        assertEquals("the newest", 3, album.indexNear(99, at + 10L * 86_400_000))
        assertNull(timelineOf(oldestFirst = true).indexNear(99, at))
    }

    @Test
    fun `the photo at the top stays when the phone is turned and turned back`() {
        val state = state()
        state.scrollBy(5000f)
        val key = state.position().key
        val level = state.level

        state.resize(turned)
        assertEquals(key, state.position().key)
        state.resize(phone)
        assertEquals(key, state.position().key)
        assertEquals(level, state.level)
    }

    @Test
    fun `what floats over the photos does not move them`() {
        val state = state()
        state.scrollBy(5000f)
        val before = state.position()
        state.resize(phone.copy(bottom = 150))
        assertEquals(before, state.position())
    }

    @Test
    fun `what appears above the photos does not move those someone looks at`() {
        for (scrolled in listOf(20f, 5000f)) {
            val state = state()
            state.scrollBy(scrolled)
            val before = checkNotNull(state.stage()).rectOf(40)
            state.resize(phone.copy(top = 190))
            assertEquals(before, checkNotNull(state.stage()).rectOf(40))
            state.resize(phone)
            assertEquals(before, checkNotNull(state.stage()).rectOf(40))
        }
    }

    @Test
    fun `at the very top it pushes them down`() {
        val state = state()
        state.resize(phone.copy(top = 190))
        assertEquals(190f, checkNotNull(state.stage()).headingTop(0))
        assertFalse(state.canScrollBackward)
        state.resize(phone)
        assertEquals(50f, checkNotNull(state.stage()).headingTop(0))
    }

    @Test
    fun `photos move up when more leaves above them than was scrolled`() {
        val state = state()
        state.resize(phone.copy(top = 190))
        state.scrollBy(60f)
        state.resize(phone)
        assertFalse(state.canScrollBackward)
        assertEquals(50f, checkNotNull(state.stage()).headingTop(0))
    }

    @Test
    fun `new photos keep their place after something appeared above`() =
        runTest {
            val state = state(Position(key = 500, order = photos[500].second.toEpochMillis()))
            state.resize(phone.copy(top = 190))
            val before = state.top()

            state.show(timelineOf(*daily(1010L downTo 1L)))

            assertEquals(before.first, state.top().first)
            assertEquals(before.second, state.top().second, 1f)
        }

    @Test
    fun `scrolled, the photos are covered down to the bar only`() {
        val state = state()
        assertEquals(50, state.covered)
        state.scrollBy(10f)
        assertEquals(40, state.covered)
        state.scrollBy(500f)
        assertEquals(20, state.covered)
    }

    @Test
    fun `comes back to its place after the process ended`() =
        runTest {
            val state = state()
            state.zoomForTest(1)
            state.scrollBy(3000f)
            val saved = with(GridState.Saver) { SaverScope { true }.save(state) }

            val restored = checkNotNull(GridState.Saver.restore(checkNotNull(saved)))
            assertEquals("before it has anything to show", state.position(), restored.position())
            restored.resize(phone)
            restored.place(timelineOf(*photos))

            assertEquals(state.top().first, restored.top().first)
            assertEquals(state.top().second, restored.top().second, 1f)
            assertEquals(state.level, restored.level)
        }

    /** Zooms as far as [levels] denser with two fingers, and lets the grid come to rest without the animation. */
    private fun GridState.zoomForTest(levels: Int) {
        val target = level + levels
        repeat(1000) { if (level != target) pinch(Offset(200f, 400f), 0f, if (levels > 0) 0.99f else 1.01f) }
        assertEquals(target, level)
        resize(viewport.copy(width = viewport.width + 1))
        resize(viewport.copy(width = viewport.width - 1))
    }

    @Test
    fun `a pinch keeps the photo below the fingers`() {
        val state = state()
        state.scrollBy(5100f)
        val point = Offset(200f, 400f)
        val index = checkNotNull(state.tileAt(point))
        val began = state.level
        repeat(12) {
            state.pinch(point, pan = 0f, factor = 0.96f)
            val rect = checkNotNull(state.stage()).rectOf(index)
            assertTrue("$rect", rect.top <= point.y + 1 && rect.bottom >= point.y - 1)
        }
        assertNotEquals(began, state.level)
        assertEquals("the page does not scroll meanwhile", 0f, state.scrollBy(100f))
        state.pinch(point, pan = 30f, factor = 1f)
        val rect = checkNotNull(state.stage()).rectOf(index)
        assertTrue("moves with the fingers", rect.top <= 431 && rect.bottom >= 429)
    }

    @Test
    fun `a pinch ends at the roomiest and the densest level`() {
        val state = state()
        repeat(50) { state.pinch(Offset(200f, 400f), 0f, 1.2f) }
        assertEquals(0, state.level)
        repeat(100) { state.pinch(Offset(200f, 400f), 0f, 0.8f) }
        assertEquals(state.levels - 1, state.level)
        assertFalse(checkNotNull(state.stage()).moving)
    }

    @Test
    fun `finds the months and tiles below a finger`() {
        val state = state()
        assertEquals(0, state.headingAt(Offset(10f, 60f)))
        assertNull(state.headingAt(Offset(10f, 110f)))
        assertNull("above everything", state.headingAt(Offset(10f, 10f)))
        assertEquals(0, state.tileAt(Offset(10f, 110f)))
        assertNull(state.tileAt(Offset(10f, 60f)))
        assertEquals(0, state.tileNear(Offset(10f, 60f)))
    }

    @Test
    fun `jumps to a month`() {
        val state = state()
        state.jumpTo(state.progressOf(7))
        assertEquals(7, state.month)
        assertEquals("right below the bar", 20f, checkNotNull(state.stage()).headingTop(7), 1f)
    }

    @Test
    fun `names a month once its heading reaches the bar`() {
        val state = state()
        state.jumpTo(state.progressOf(7))
        state.scrollBy(-3f)
        assertEquals("the end of the month before still shows", 6..6, state.monthsInView)
        state.scrollBy(3f)
        assertEquals(7..7, state.monthsInView)
    }

    @Test
    fun `knows all months in view where no headings name them`() {
        val state = GridState(Position(zoom = 99))
        state.resize(phone)
        state.place(timelineOf(*daily(5000L downTo 1L)))
        val atTheBottom = checkNotNull(state.tileAt(Offset(410f, 900f - 80 - 1)))
        val last = checkNotNull(state.timeline).months.indexOfLast { it.first <= atTheBottom }
        assertTrue(last > 1)
        assertEquals(0..last, state.monthsInView)
    }

    @Test
    fun `reveals only what is out of view`() {
        val state = state()
        state.reveal(3)
        assertFalse(state.canScrollBackward)
        state.reveal(500)
        val rect = checkNotNull(state.stage()).rectOf(500)
        assertTrue(rect.top >= 20 && rect.bottom <= 900 - 80)

        val middle = state.offset
        state.scrollBy(rect.top - 21)
        val below = state.offset
        state.reveal(500)
        assertEquals("right below the bar it is in view", below, state.offset)
        state.scrollBy(2f)
        state.reveal(500)
        assertEquals(middle, state.offset)
    }

    @Test
    fun `shows nothing before it has both photos and room`() {
        val state = GridState()
        assertNull(state.stage())
        state.place(timelineOf(*photos))
        assertNull(state.stage())
        assertNull(state.tileAt(Offset.Zero))
        state.resize(phone)
        assertEquals(0, checkNotNull(state.stage()).tiles().first)
    }
}
