package elea.android.ui.photos.viewer

import androidx.compose.runtime.MonotonicFrameClock
import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import elea.android.ui.photos.daily
import elea.android.ui.photos.timelineOf
import elea.core.Area
import elea.core.PhotoEdit
import elea.core.PhotoSize
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.advanceUntilIdle
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class ViewerStateTest {
    private val timeline = timelineOf(*daily(1L..5L))
    private val state = ViewerState().apply { room = Size(1000f, 2000f) }
    private val whole = Rect(0f, 500f, 1000f, 1500f)
    private val tile = Rect(0f, 0f, 100f, 100f)

    /** Runs [test] with a clock of 16 milliseconds a frame. */
    private fun animated(test: suspend TestScope.(CoroutineScope) -> Unit) =
        runTest {
            val clock =
                object : MonotonicFrameClock {
                    override suspend fun <R> withFrameNanos(onFrame: (Long) -> R): R {
                        delay(16)
                        return onFrame(testScheduler.currentTime * 1_000_000)
                    }
                }
            withContext(clock) { test(this) }
        }

    @Test
    fun `a photo comes out of its tile and goes back into it`() =
        animated { scope ->
            scope.launch { state.open(timeline, 2) }
            advanceTimeBy(150)

            assertEquals(3L, state.key)
            assertFalse(state.isOpen)
            assertFalse("not while it moves", state.turns)
            val underWay = state.box(tile)
            assertTrue("$underWay", underWay.width > 100 && underWay.width < 1000)

            advanceUntilIdle()
            assertTrue(state.isOpen && state.turns)
            assertEquals(whole, state.box(tile))

            scope.launch { state.close() }
            advanceTimeBy(150)
            assertTrue(state.closing)
            assertFalse(state.showsBars)
            advanceUntilIdle()
            assertNull(state.key)
            assertFalse(state.closing)
        }

    @Test
    fun `closing while it still opens turns around where it is`() =
        animated { scope ->
            scope.launch { state.open(timeline, 0) }
            advanceTimeBy(200)
            val before = state.opened

            scope.launch { state.close() }
            advanceTimeBy(40)
            assertTrue("$before, then ${state.opened}", state.opened <= before && state.opened > before / 2)

            advanceUntilIdle()
            assertNull(state.key)
        }

    @Test
    fun `an enlarged photo closes from where it is, all of it drawn`() =
        animated { scope ->
            scope.launch { state.open(timeline, 0) }
            advanceUntilIdle()
            state.pinch(Offset(500f, 1000f), Offset.Zero, 4f)
            val enlarged = state.box(tile)
            assertEquals(4000f, enlarged.width, 1f)
            assertEquals(enlarged, state.place())
            assertFalse("a swipe moves the photo about", state.turns)

            state.pullTo(Pull(Offset(10f, 0f), 0.1f))

            assertEquals("a page does not draw beyond its edges", whole, state.place())
            assertEquals("the screen still shows it enlarged", 3880f, state.box(tile).width, 1f)
            scope.launch { state.release() }
            advanceUntilIdle()
            assertEquals(enlarged, state.box(tile))
        }

    @Test
    fun `a photo that was let go can be turned again`() =
        animated { scope ->
            scope.launch { state.open(timeline, 0) }
            advanceUntilIdle()
            state.pullTo(Pull(Offset(-10f, 20f), 0.1f))
            assertFalse(state.turns)

            state.release()

            assertTrue(state.turns)
        }

    @Test
    fun `a double tap ends exactly at its goal`() =
        animated { scope ->
            state.toggleZoom(Offset(0f, 1000f))
            assertEquals(Frame.CLOSE_UP, state.zoom.scale)
            scope.launch { state.toggleZoom(Offset.Zero) }
            advanceUntilIdle()
            assertEquals(Zoom(), state.zoom)
        }

    @Test
    fun `the next photo is shown whole, and one that is gone gives way to the next`() =
        animated { scope ->
            scope.launch { state.open(timeline, 1) }
            advanceUntilIdle()
            state.pinch(Offset(500f, 1000f), Offset.Zero, 4f)

            state.turnTo(timeline, 2)

            assertEquals(3L, state.key)
            assertEquals(Zoom(), state.zoom)
            assertEquals(2, state.indexIn(timeline))
            assertEquals("a new photo before it", 3, state.indexIn(timelineOf(*daily(0L..5L))))
            val without = daily(1L..5L).filter { it.first != 3L }.toTypedArray()
            assertEquals("trashed", 4L, state.indexIn(timelineOf(*without))?.let(timelineOf(*without)::key))
            assertNull("nothing left", state.indexIn(timelineOf()))
        }

    @Test
    fun `another photo of its stack is shown whole and goes back into the same tile`() =
        animated { scope ->
            scope.launch { state.open(timeline, 1) }
            advanceUntilIdle()
            state.pinch(Offset(500f, 1000f), Offset.Zero, 4f)
            state.turnWithin(2)
            assertEquals("nothing else was picked", 4f, state.zoom.scale, 0.01f)

            state.turnWithin(20)

            assertEquals(20L to 2L, state.key to state.entry)
            assertEquals(Zoom(), state.zoom)
            assertEquals(1, state.indexIn(timeline))
            val again = restored()
            assertEquals(20L to 2L, again?.key to again?.entry)

            state.turnTo(timeline, 1)
            assertEquals("the page is still its", 20L, state.key)
            state.turnTo(timeline, 2)
            assertEquals(3L to 3L, state.key to state.entry)
        }

    @Test
    fun `what is open outlasts the end of the process, what is on its way out does not`() =
        animated { scope ->
            scope.launch { state.open(timeline, 1) }
            advanceUntilIdle()
            state.controls = false

            val again = restored()
            assertEquals(2L, again?.key)
            assertTrue(again?.isOpen == true && !again.controls)

            scope.launch { state.close() }
            advanceTimeBy(50)
            assertNull(restored()?.key)
        }

    private fun restored(): ViewerState? {
        val saved = with(ViewerState.Saver) { SaverScope { true }.save(state) }
        return ViewerState.Saver.restore(checkNotNull(saved))
    }

    @Test
    fun `names stay while turning, and the next photo to be opened has none`() =
        animated { scope ->
            state.open(timeline, 1)
            assertFalse(state.showsFaces)
            state.toggleNames()
            assertTrue(state.showsFaces)
            state.turnTo(timeline, 2)
            assertTrue(state.showsFaces)
            assertTrue(checkNotNull(restored()).names)

            state.controls = false
            assertFalse("they go with the bars", state.showsFaces)
            scope.launch { state.close() }
            advanceUntilIdle()
            state.open(timeline, 1)
            assertFalse(state.showsFaces)
        }

    @Test
    fun `one face is pointed at until the photo is turned or the names are asked for`() =
        animated {
            state.open(timeline, 1)
            state.controls = false
            state.point(7)
            assertTrue("it needs what it comes with", state.showsFaces)
            state.turnTo(timeline, 2)
            assertFalse(state.showsFaces)

            state.point(7)
            state.toggleNames()
            assertFalse("the button takes it away as well", state.showsFaces)
            state.toggleNames()
            assertTrue(state.names)
        }

    @Test
    fun `while a face is framed nothing turns and nothing floats over the photo`() =
        animated { scope ->
            state.open(timeline, 1)
            state.toggleNames()
            state.frame(7)
            assertFalse(state.turns)
            assertFalse(state.showsBars)
            assertFalse(state.showsFaces)
            assertEquals(Framing(7), restored()?.framing)

            state.endFraming()
            assertTrue(state.turns)
            assertTrue(state.showsFaces)
            state.frame(null)
            assertEquals(Framing(null), restored()?.framing)
            scope.launch { state.close() }
            advanceUntilIdle()
            assertNull(state.framing)
        }

    @Test
    fun `while a photo is edited nothing turns, and turning away ends it`() =
        animated {
            state.open(timeline, 1)
            state.edit()
            assertFalse(state.turns)
            assertFalse(state.showsBars)
            assertEquals(true, restored()?.editing)

            state.endEditing()
            assertTrue(state.turns)
            state.edit()
            state.turnTo(timeline, 2)
            assertFalse("the photo is gone, and another one takes its place", state.editing)
        }

    @Test
    fun `goes on to the next result when one leaves the search`() =
        animated {
            val found = timelineOf(*daily(listOf(4L, 2L, 7L)), ranks = intArrayOf(0, 1, 2))
            state.open(found, 1)
            val left = timelineOf(*daily(listOf(4L, 7L)), ranks = intArrayOf(0, 2))
            assertEquals(1, state.indexIn(left))
        }

    @Test
    fun `a video plays from its original until it no longer shall or the viewer closes`() =
        animated { scope ->
            state.keepOriginal(true)
            state.open(timeline, 1)
            state.keepOriginal(true)
            state.turnTo(timeline, 2)
            assertFalse(state.playsOriginal(3))
            state.keepOriginal(true)
            state.keepOriginal(false)
            assertFalse(state.playsOriginal(3))
            assertTrue("turned away from", state.playsOriginal(2))

            scope.launch { state.close() }
            advanceUntilIdle()
            assertFalse(state.playsOriginal(2))
        }

    /** What the square photo shown is the right half of. */
    private val original = Original(PhotoSize(2000, 1000), PhotoEdit(crop = Area(0.5, 0.0, 0.5, 1.0)))

    @Test
    fun `the original takes the place of the photo, whole as well`() =
        animated { scope ->
            scope.launch { state.open(timeline, 2) }
            advanceUntilIdle()
            state.compare(original)
            assertEquals(Rect(0f, 750f, 1000f, 1250f), state.place())
            state.compare(null)
            assertEquals(whole, state.place())
        }

    @Test
    fun `the original of an enlarged photo shows the same part, and goes on to what was cut off`() =
        animated { scope ->
            scope.launch { state.open(timeline, 2) }
            advanceUntilIdle()
            state.pinch(Offset(500f, 1000f), Offset.Zero, 4f)
            val enlarged = state.place()
            state.compare(original)
            assertEquals("its right half", enlarged, state.place().let { it.copy(left = it.center.x) })

            state.pinch(Offset(500f, 1000f), Offset(4000f, 0f), 1f)
            assertEquals(
                "its left half",
                enlarged,
                state.place().let { it.copy(right = it.center.x) },
            )
            state.compare(null)
            assertEquals("as near as the photo has it", Rect(0f, -1000f, 4000f, 3000f), state.place())
        }

    @Test
    fun `after a look at the original the photo is where it was`() =
        animated { scope ->
            scope.launch { state.open(timeline, 2) }
            advanceUntilIdle()
            state.pinch(Offset(100f, 700f), Offset.Zero, 30f)
            val before = state.zoom
            state.compare(original)
            assertEquals("no larger than that", Frame.MAX_SCALE, state.zoom.scale, 0f)
            state.compare(original.copy())
            state.compare(null)
            assertEquals(before, state.zoom)
        }

    @Test
    fun `what is done to a photo is done to the one shown`() =
        animated { scope ->
            scope.launch { state.open(timeline, 2) }
            advanceUntilIdle()
            state.compare(original)
            state.frame(null)
            state.compare(original)
            assertEquals(whole, state.place())
        }

    @Test
    fun `text stays on while turning, and the next photo to be opened has none`() =
        animated { scope ->
            scope.launch { state.open(timeline, 0) }
            advanceUntilIdle()
            assertTrue("words that were searched for", state.showsFound)
            assertFalse(state.showsText)

            state.toggleText()
            state.turnTo(timeline, 1)
            assertTrue(state.showsText)
            assertFalse(state.showsFound)
            state.controls = false
            assertTrue("without the bars as well", state.showsText)
            assertEquals(true, checkNotNull(restored()).text)

            state.toggleText()
            assertFalse(state.showsText)
            state.controls = true
            assertFalse("put away", state.showsFound)

            state.show(timeline, 2)
            assertTrue(state.showsFound)
            assertNull(checkNotNull(restored()).text)
        }

    @Test
    fun `text and names are not on the photo at once`() =
        animated { scope ->
            scope.launch { state.open(timeline, 0) }
            advanceUntilIdle()
            state.toggleNames()
            assertFalse(state.showsFound)
            state.toggleText()
            assertTrue(state.showsText)
            assertFalse(state.showsFaces)
            state.toggleNames()
            assertTrue(state.showsFaces)
            assertFalse(state.showsText)
            state.toggleText()
            state.point(7)
            assertTrue(state.showsFaces)
            assertFalse(state.showsText)
        }

    @Test
    fun `the bars make room for a selection, and text for what is done to the photo`() =
        animated { scope ->
            scope.launch { state.open(timeline, 0) }
            advanceUntilIdle()
            state.toggleText()
            state.selects = true
            assertFalse(state.showsBars)
            assertTrue(state.showsText)
            state.selects = false
            assertTrue(state.showsBars)

            state.edit()
            assertFalse(state.showsText)
            state.endEditing()
            state.pullTo(Pull(Offset(0f, 20f), 0.1f))
            assertFalse("not while it is pulled away", state.showsText)
        }

    @Test
    fun `the versions are looked through until the photo is turned or worked on`() =
        animated { scope ->
            scope.launch { state.open(timeline, 1) }
            advanceUntilIdle()
            state.toggleNames()
            state.controls = false
            state.lookThroughVersions()
            assertTrue("where they are to choose from", state.showsBars)
            assertFalse("faces are elsewhere on them", state.showsFaces)
            assertFalse(state.showsFound)
            assertTrue(checkNotNull(restored()).versions)

            state.endVersions()
            assertTrue(state.showsFaces)
            state.lookThroughVersions()
            state.turnTo(timeline, 2)
            assertFalse(state.versions)

            state.lookThroughVersions()
            state.turnWithin(20)
            assertFalse(state.versions)
            state.lookThroughVersions()
            scope.launch { state.close() }
            advanceUntilIdle()
            assertFalse(state.versions)
        }

    @Test
    fun `a version that is chosen stays as it was looked at`() =
        animated { scope ->
            scope.launch { state.open(timeline, 2) }
            advanceUntilIdle()
            state.pinch(Offset(500f, 1000f), Offset.Zero, 4f)
            val from = PhotoEdit.NONE
            val to = PhotoEdit(crop = Area(0.25, 0.25, 0.5, 0.5))
            val size = PhotoSize(4000, 4000)
            state.compare(OtherEdit(size, from, to))
            val seen = state.zoom
            assertEquals("half as many pixels as wide", 2f, seen.scale, 0.01f)

            state.compare(OtherEdit(size, to, to))
            assertEquals(seen, state.zoom)
            state.compare(null)
            assertEquals(seen.scale, state.zoom.scale, 0.001f)
        }
}
