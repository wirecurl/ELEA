package elea.android.ui.photos.comparison

import androidx.compose.runtime.MonotonicFrameClock
import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.ui.geometry.Offset
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.Zoom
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
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class StageStateTest {
    private val frame = Frame(1000f, 1000f, 1.5f)
    private val stage = StageState().apply { width = 1000f }
    private val left = StageState.Leaving(-1, listOf(1, 2))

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
    fun `the next photos follow those that leave, from where the finger let go`() =
        animated { scope ->
            var shows = 0
            stage.pushTo(-300f)
            scope.launch { stage.turn(left) { shows += 1 } }
            advanceTimeBy(20)

            assertEquals(1, shows)
            assertEquals(left, stage.leaving)
            assertTrue("${stage.push}", stage.push > 0 && stage.push <= 700)

            advanceUntilIdle()
            assertEquals(0f, stage.push)
            assertNull(stage.leaving)
        }

    @Test
    fun `a finger holds what moves, and those that were pushed go back`() =
        animated { scope ->
            scope.launch { stage.turn(left) {} }
            advanceTimeBy(60)
            scope.launch { stage.hold() }
            advanceTimeBy(5)
            val held = stage.push
            advanceTimeBy(200)
            assertTrue("$held", held > 0)
            assertEquals(held, stage.push)
            assertEquals("those that leave are still beside", left, stage.leaving)

            scope.launch { stage.release() }
            advanceUntilIdle()
            assertEquals(0f, stage.push)
            assertNull(stage.leaving)
        }

    @Test
    fun `a double tap enlarges what is under it, the next one shows all again`() =
        animated {
            val point = Offset(300f, 500f)
            stage.toggleZoom(frame, point)
            assertTrue(stage.zoom.scale > 1)
            assertTrue("the left of it", stage.zoom.x < 0.5f)
            stage.toggleZoom(frame, point)
            assertEquals(Zoom(), stage.zoom)
        }

    @Test
    fun `enlarged photos are moved no further than to their edge`() {
        stage.pinch(frame, Offset(500f, 500f), Offset(5000f, 0f), 4f)
        assertEquals(0f, frame.placeIn(stage.zoom).left, 0.01f)
    }

    @Test
    fun `fingers on a photo of another shape begin at what it shows`() {
        val tall = Frame(1000f, 1000f, 0.25f)
        stage.pinch(frame, Offset.Zero, Offset.Zero, 3f)
        val before = tall.placeIn(stage.zoom)
        stage.pinch(tall, Offset(500f, 500f), Offset(0f, 10f), 1f)
        assertEquals(before.left, tall.placeIn(stage.zoom).left, 0.01f)
    }

    @Test
    fun `what they show outlasts the end of the process`() {
        stage.pinch(frame, Offset(100f, 500f), Offset.Zero, 3f)
        val saved = with(StageState.Saver) { SaverScope { true }.save(stage) }
        assertEquals(stage.zoom, StageState.Saver.restore(checkNotNull(saved))?.zoom)
    }
}
