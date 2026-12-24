package elea.android.ui.places

import androidx.compose.runtime.MonotonicFrameClock
import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.ui.geometry.Offset
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.withContext
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class MapStateTest {
    private val berlin = placeAt(1, 52.5, 13.4, count = 9)
    private val potsdam = placeAt(2, 52.4, 13.06)
    private val rome = placeAt(3, 41.9, 12.5)

    private fun state(moved: MapView? = null) =
        MapState(moved).apply {
            frame = MapFrame(400, 600, 1f)
            places = listOf(berlin, potsdam, rome)
        }

    /** Runs [block] with a clock of 16 milliseconds a frame. */
    private fun animated(block: suspend () -> Unit) =
        runTest {
            val clock =
                object : MonotonicFrameClock {
                    override suspend fun <R> withFrameNanos(onFrame: (Long) -> R): R {
                        delay(16)
                        return onFrame(testScheduler.currentTime * 1_000_000)
                    }
                }
            withContext(clock) { block() }
        }

    @Test
    fun `shows all places until the user moves it`() {
        val state = state()
        val whole = state.view
        state.places = listOf(berlin)
        assertTrue(state.view.zoom > whole.zoom)
        state.pan(Offset(10f, 0f))
        val moved = state.view
        state.places = listOf(berlin, potsdam, rome)
        assertEquals(moved, state.view)
    }

    @Test
    fun `finding room and places by itself is not moving it, a finger and the buttons are`() =
        animated {
            val state = state()
            state.frame = MapFrame(600, 400, 1f)
            state.start = rome.point
            assertFalse(state.isMoved)
            assertTrue(state().apply { pan(Offset(10f, 0f)) }.isMoved)
            assertTrue(state().apply { pinch(Offset(200f, 300f), Offset.Zero, 2f) }.isMoved)
            assertTrue(state().apply { zoomBy(1) }.isMoved)
        }

    @Test
    fun `begins at a point as long as the user did not move it`() {
        val state = state()
        state.start = berlin.point
        state.start = rome.point
        assertEquals(MapView(rome.point, FITTED_ZOOM), state.view)
        state.pan(Offset(10f, 0f))
        val moved = state.view
        state.start = berlin.point
        assertEquals(moved, state.view)
    }

    @Test
    fun `a marker of several places goes closer until they part`() =
        animated {
            val state = state()
            val shared = state.clusters.single { it.places.size == 2 }
            assertTrue(state.part(shared))
            assertEquals(3, state.clusters.size)
            assertFalse(state.part(state.clusters.first()))
        }

    @Test
    fun `places at one spot do not hold it up for ever`() =
        animated {
            val state = state()
            val twins = listOf(berlin, placeAt(4, 52.5, 13.4))
            state.places = twins
            val shared = state.clusters.single()
            assertTrue(state.part(shared))
            assertFalse(state.part(state.clusters.single()))
        }

    @Test
    fun `steps to whole levels and stops at the last one`() =
        animated {
            val state = state(MapView(berlin.point, 17.6))
            state.zoomBy(1)
            assertEquals(19.0, state.view.zoom, 0.0)
            assertFalse(state.canZoomIn)
            state.zoomBy(-1)
            assertEquals(18.0, state.view.zoom, 1e-9)
            assertTrue(state.canZoomIn && state.canZoomOut)
        }

    @Test
    fun `comes back where it was once the process ended`() {
        val saver = SaverScope { true }

        fun MapState.again() = with(MapState.Saver) { saver.save(this@again)?.let(::restore) ?: MapState() }
        val view = MapView(rome.point, 9.5)
        assertEquals(view, state(view).again().apply { frame = MapFrame(400, 600, 1f) }.view)

        val untouched = state().again()
        untouched.frame = MapFrame(400, 600, 1f)
        untouched.places = listOf(berlin, potsdam, rome)
        assertEquals(state().view, untouched.view)
    }
}
