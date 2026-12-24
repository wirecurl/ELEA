package elea.android.ui.photos.slideshow

import elea.android.ui.photos.daily
import elea.android.ui.photos.timelineOf
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.measureTime

class SlideshowTest {
    private fun timeline(vararg keys: Long) = timelineOf(*daily(keys.asIterable()))

    private fun Slideshow<String>.wantedKeys() = wanted.map { it.key }

    /** Answers with the pictures it wants, except of those with the keys [missing], until it wants no more. */
    private fun Slideshow<String>.load(vararg missing: Long): Slideshow<String> {
        while (true) {
            val slide = wanted.firstOrNull { it.key !in answered } ?: break
            answered += slide.key
            arrived(slide.key, "picture ${slide.key}".takeIf { slide.key !in missing })
            answered.retainAll(wantedKeys().toSet())
        }
        return this
    }

    private val answered = mutableSetOf<Long>()

    private fun Slideshow<String>.key() = shown?.key

    @Test
    fun `shows all from the first one on and then over again from there`() {
        val show = Slideshow<String>(timeline(1, 2, 3, 4), from = 2).load()
        val keys =
            (1..5).map {
                show.next()
                show.load().key()
            }
        assertEquals(listOf(4L, 3L, 4L, 3L, 4L), keys)
    }

    @Test
    fun `goes back beyond where it began, but not before the first one`() {
        val show = Slideshow<String>(timeline(1, 2, 3), from = 1).load()
        assertTrue(show.canGoBack)
        show.previous()
        assertEquals(1L, show.load().key())
        assertFalse(show.canGoBack)
        show.previous()
        assertEquals(1L, show.load().key())
    }

    @Test
    fun `shows only the picked ones, in their order`() {
        val show = Slideshow<String>(timeline(1, 2, 3, 4, 5), from = 1, picked = setOf(4, 2)).load()
        assertEquals(2L, show.key())
        show.next()
        assertEquals(4L, show.load().key())
        show.next()
        assertEquals(2L, show.load().key())
    }

    @Test
    fun `keeps the one before until the next is there, and below it until it is covered`() {
        val show = Slideshow<String>(timeline(1, 2, 3, 4, 5), from = 0)
        assertTrue(show.isWaiting)
        assertEquals(listOf(1L, 2L, 3L), show.wantedKeys())
        show.arrived(1, "one")
        assertFalse(show.isWaiting)
        show.next()
        assertEquals(1L, show.key())
        assertTrue(show.isWaiting)
        show.arrived(2, "two")
        assertEquals(2L, show.key())
        assertEquals(1L, show.under?.key)
        show.covered()
        assertNull(show.under)
    }

    @Test
    fun `keeps no more pictures than it needs`() {
        val timeline = timeline(1, 2, 3, 4, 5, 6)
        val show = Slideshow<String>(timeline, from = 0).load()
        repeat(3) {
            show.next()
            show.load()
            show.covered()
        }
        val kept = (0 until timeline.size).filter { show.picture(Slide(timeline, it)) != null }
        assertEquals(listOf(3, 4, 5), kept)
    }

    @Test
    fun `passes over what cannot be shown, the way it was going`() {
        val show = Slideshow<String>(timeline(1, 2, 3, 4), from = 0).load(3)
        show.next()
        show.next()
        assertEquals(4L, show.load(3).key())
        show.previous()
        assertEquals(2L, show.load(3).key())
        assertFalse(show.isStuck)
    }

    @Test
    fun `turns round when the first one cannot be shown`() {
        val show = Slideshow<String>(timeline(1, 2, 3), from = 1).load(1)
        show.previous()
        assertEquals(2L, show.load(1).key())
        assertFalse(show.isStuck)
    }

    @Test
    fun `gives up after three in a row until it is to try again`() {
        val show = Slideshow<String>(timeline(1, 2, 3, 4, 5, 6), from = 0).load(2, 3, 4)
        show.next()
        show.load(2, 3, 4)
        assertTrue(show.isStuck)
        assertFalse("nowhere to go", show.canGoOn || show.canGoBack)
        assertEquals("what was there stays", 1L, show.key())
        assertEquals(emptyList<Long>(), show.wantedKeys())
        show.next()
        assertTrue(show.isStuck)

        show.retry()
        assertFalse(show.isStuck)
        assertEquals(1, show.tries)
        answered.clear()
        assertEquals(4L, show.load().key())
    }

    @Test
    fun `gives up when there is nothing at all to show`() {
        val show = Slideshow<String>(timeline(1, 2), from = 0).load(1, 2)
        assertTrue(show.isStuck)
        assertNull(show.key())
    }

    @Test
    fun `a single one shows again and again`() {
        val show = Slideshow<String>(timeline(1), from = 0).load()
        assertFalse(show.canGoOn)
        val turn = show.turn
        show.next()
        assertEquals(turn + 1, show.turn)
        assertEquals(1L, show.load().key())
        assertNull(show.under)
    }

    @Test
    fun `so does the only one that can be shown`() {
        val show = Slideshow<String>(timeline(1, 2), from = 0).load(2)
        repeat(4) {
            val turn = show.turn
            show.next()
            assertEquals(1L, show.load(2).key())
            assertEquals(turn + 1, show.turn)
            assertFalse(show.isStuck)
        }
    }

    @Test
    fun `goes on from the same one when others come or go`() {
        val show = Slideshow<String>(timeline(1, 2, 3), from = 1).load()
        val turn = show.turn
        show.follow(timelineOf(9L to daily(listOf(1L))[0].second.plusDays(1), *daily(listOf(1L, 2L, 3L))))
        assertEquals(2L, show.load().key())
        assertEquals(turn, show.turn)
        assertEquals(2, show.index)
        show.next()
        assertEquals(3L, show.load().key())
    }

    @Test
    fun `goes on to the next one when what it shows is gone`() {
        val all = daily(listOf(1L, 2L, 3L))
        val show = Slideshow<String>(timelineOf(*all), from = 1).load()
        show.follow(timelineOf(all[0], all[2]))
        assertEquals(3L, show.load().key())
    }

    @Test
    fun `is empty once everything is gone`() {
        val show = Slideshow<String>(timeline(1, 2, 3), from = 0, picked = setOf(1L)).load()
        show.follow(timeline(2, 3))
        assertTrue(show.isEmpty)
        show.next()
        assertEquals(emptyList<Long>(), show.wantedKeys())
        show.follow(timeline())
        assertTrue(show.isEmpty)
    }

    @Test
    fun `a pause does not begin the time anew, another slide does`() =
        runBlocking {
            val show = Slideshow<String>(timeline(1, 2), from = 0).load()
            assertTrue(show.isFresh)
            val first = launch(start = CoroutineStart.UNDISPATCHED) { show.linger(1.hours) }
            delay(60)
            first.cancelAndJoin()
            assertFalse(show.isFresh)
            val left = measureTime { show.linger(100.milliseconds) }
            assertTrue("waited $left", left < 90.milliseconds)

            val second = launch(start = CoroutineStart.UNDISPATCHED) { show.linger(1.hours) }
            show.next()
            show.load()
            second.cancelAndJoin()
            assertTrue("what is left of the one before counts for nothing", show.isFresh)
        }
}
