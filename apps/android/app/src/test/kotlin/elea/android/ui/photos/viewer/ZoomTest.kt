package elea.android.ui.photos.viewer

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ZoomTest {
    private val wide = Frame(1000f, 2000f, 2f)

    private fun Frame.under(
        zoom: Zoom,
        point: Offset,
    ): Offset = place(zoom).let { Offset((point.x - it.left) / it.width, (point.y - it.top) / it.height) }

    private fun assertNear(
        expected: Offset,
        actual: Offset,
    ) = assertTrue("$expected, was $actual", (expected - actual).getDistance() < 1e-3f)

    @Test
    fun `a photo fits as large as it can, in the middle`() {
        assertEquals(Size(1000f, 500f), wide.fitted)
        assertEquals(Rect(0f, 750f, 1000f, 1250f), wide.place(Zoom()))
        assertEquals(Size(500f, 2000f), Frame(1000f, 2000f, 0.25f).fitted)
    }

    @Test
    fun `without room or a shape there is nothing to show`() {
        for (frame in listOf(Frame(0f, 0f, 1f), Frame(100f, 100f, 0f), Frame(100f, 100f, Float.NaN))) {
            assertEquals(Size.Zero, frame.fitted)
            assertEquals(Zoom(), frame.zoomAt(Zoom(), 2f, Offset(5f, 5f)))
            assertEquals(Zoom(), frame.pan(Zoom(), Offset(5f, 5f)))
        }
    }

    @Test
    fun `zooming keeps what is under the finger there`() {
        // Large enough that no edge gets in the way.
        val before = Zoom(8f, 0.5f, 0.5f)
        val point = Offset(300f, 1200f)

        val after = wide.zoomAt(before, 1.5f, point)

        assertEquals(12f, after.scale, 1e-3f)
        assertNear(wide.under(before, point), wide.under(after, point))
    }

    @Test
    fun `a photo gets neither smaller than it fits nor larger than the limit`() {
        assertEquals(Zoom(), wide.zoomAt(Zoom(2f), 0.1f, Offset(100f, 900f)))
        assertEquals(Frame.MAX_SCALE, wide.zoomAt(Zoom(), 1000f, Offset(500f, 1000f)).scale)
        assertEquals(Zoom(2f), wide.zoomAt(Zoom(2f), 0f, Offset.Zero))
    }

    @Test
    fun `its edges stay outside, and across the shorter way it stays in the middle`() {
        val panned = wide.pan(Zoom(2f), Offset(10_000f, 10_000f))

        // Twice as large it is 2000 by 1000, still less high than the room.
        assertEquals(Rect(0f, 500f, 2000f, 1500f), wide.place(panned))
        assertEquals(1000f, wide.place(wide.pan(Zoom(2f), Offset(-10_000f, 0f))).right, 1e-2f)
    }

    @Test
    fun `a double tap goes close to what is under it, and back`() {
        val point = Offset(100f, 1000f)

        val close = wide.toggle(Zoom(), point)

        assertEquals(Frame.CLOSE_UP, close.scale)
        assertNear(wide.under(Zoom(), point), wide.under(close, point))
        assertEquals(Zoom(), wide.toggle(close, point))
    }

    @Test
    fun `a zoom follows from where the photo is`() {
        val zoom = Zoom(8f, 0.4f, 0.6f)

        val found = wide.zoomOf(wide.place(zoom))

        assertEquals(zoom.scale, found.scale, 1e-3f)
        assertNear(Offset(zoom.x, zoom.y), Offset(found.x, found.y))
        assertEquals(Zoom(), wide.zoomOf(Rect.Zero))
    }
}
