package elea.android.ui.photos.edit

import androidx.compose.runtime.BroadcastFrameClock
import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.dp
import elea.core.PhotoSize
import elea.engine.CropGrip
import elea.engine.PhotoDraft
import elea.engine.Setting
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class StageZoomTest {
    private val state =
        EditorState(Step(PhotoDraft(PhotoSize(4000, 3000)))).apply { stage = Rect(0f, 0f, 400f, 300f) }
    private val zoom = StageZoom()
    private val placement get() = zoom.placementOf(state)

    /** Of the photo below a place on the screen. */
    private fun pointAt(place: Offset) = (place - placement.origin) / placement.scale

    private fun assertNear(
        expected: Offset,
        actual: Offset,
    ) = assertEquals("$expected and $actual", 0f, (expected - actual).getDistance(), 2f)

    private fun TestScope.toggle(at: Offset) {
        val frames = BroadcastFrameClock()
        backgroundScope.launch(frames) { zoom.toggle(state, at) }
        runCurrent()
        repeat(40) {
            frames.sendFrame(it * 16_000_000L)
            runCurrent()
        }
    }

    @Test
    fun `what is below the fingers stays there`() {
        val at = Offset(100f, 200f)
        val point = pointAt(at)
        zoom.pinch(state, at, Offset.Zero, 3f)
        assertEquals(0.3f, placement.scale, 1e-4f)
        assertNear(point, pointAt(at))
        zoom.pinch(state, at, Offset(-30f, 10f), 1f)
        assertNear(point, pointAt(Offset(70f, 210f)))
        zoom.pinch(state, at, Offset(4000f, 4000f), 1f)
        assertEquals("the photo has no edge within the room", Offset.Zero, placement.origin)
        zoom.pinch(state, at, Offset.Zero, 0.01f)
        assertEquals(state.placement, placement)
    }

    @Test
    fun `two taps show a pixel of the photo as one of the screen, and two more all of it`() =
        runTest {
            val at = Offset(300f, 100f)
            val point = pointAt(at)
            toggle(at)
            assertEquals(1f, placement.scale, 1e-3f)
            assertNear(point, pointAt(at))
            toggle(Offset(10f, 10f))
            assertEquals(state.placement, placement)
        }

    @Test
    fun `a small photo gets larger all the same`() =
        runTest {
            state.stage = Rect(0f, 0f, 8000f, 6000f)
            toggle(Offset(4000f, 3000f))
            assertEquals(5f, placement.scale, 1e-3f)
        }

    @Test
    fun `it goes by what the crop leaves, also when that changes under it`() {
        zoom.pinch(state, Offset(400f, 300f), Offset.Zero, 4f)
        state.change(state.draft.dragged(CropGrip(1, 0), -2000.0, 0.0))
        val crop = placement.rectOf(state.draft.crop)
        assertEquals("all of the room is filled", state.room, crop.intersect(state.room))
        assertEquals(0.4f, placement.scale, 1e-3f)
    }

    @Test
    fun `it outlasts the end of the process, and shows the same place in another room`() {
        zoom.pinch(state, Offset(300f, 100f), Offset.Zero, 3f)
        val middle = pointAt(state.room.center)
        val saved = with(StageZoom.Saver) { SaverScope { true }.save(zoom) }
        val back = checkNotNull(StageZoom.Saver.restore(checkNotNull(saved)))
        assertEquals(placement, back.placementOf(state))
        state.stage = Rect(0f, 0f, 1000f, 750f)
        assertNear(middle, pointAt(state.room.center))
    }

    @Test
    fun `grain gets finer with every doubling, as far as there are cells of it`() {
        state.change(state.colour.with(Setting.GRAIN, 40.0))

        fun times() = checkNotNull(state.grainShape(isCropping = false, zoom)).times
        assertEquals(1, times())
        zoom.pinch(state, Offset.Zero, Offset.Zero, 1.3f)
        assertEquals(1, times())
        zoom.pinch(state, Offset.Zero, Offset.Zero, 1.3f)
        assertEquals(2, times())
        zoom.pinch(state, Offset.Zero, Offset.Zero, 10f)
        assertEquals(8, times())
        assertEquals(400 to 300, state.grainShape(isCropping = false, zoom)?.run { width to height })
        state.stage = Rect(0f, 0f, 1600f, 1200f)
        assertEquals("no more than 8 million pixels", 2, times())
    }

    @Test
    fun `the controls get what the photo leaves in full height`() {
        assertEquals(915.dp - 64.dp - 536.dp, sideOf(state, isWide = false, 915.dp, 402.dp))
        state.change(state.draft.dragged(CropGrip(0, 1), 0.0, -1500.0))
        assertEquals("but enough for their names", 196.dp, sideOf(state, isWide = false, 915.dp, 402.dp))
        state.change(state.draft.dragged(CropGrip(1, 0), -3500.0, 0.0))
        assertEquals("and no more than half", 457.5.dp, sideOf(state, isWide = false, 915.dp, 402.dp))
        assertEquals("whatever the crop leaves", 264.dp, sideOf(state, isWide = true, 915.dp, 402.dp))
        val large = sideOf(state, isWide = true, 915.dp, 402.dp, fontScale = 2f)
        assertEquals("large text needs more", 264 * 1.4f, large.value, 0.01f)
    }
}
