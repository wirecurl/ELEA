package elea.android.ui.people

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import elea.core.Area
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FaceFramesTest {
    private val photo = Rect(Offset(100f, 200f), Size(1000f, 500f))
    private val frames = FaceFrames(photo, least = 20f, tapped = Size(80f, 100f))
    private val face = Area(0.4, 0.4, 0.2, 0.2)

    private fun assertArea(
        left: Double,
        top: Double,
        width: Double,
        height: Double,
        area: Area,
    ) {
        assertEquals("left of $area", left, area.left, 1e-6)
        assertEquals("top of $area", top, area.top, 1e-6)
        assertEquals("width of $area", width, area.width, 1e-6)
        assertEquals("height of $area", height, area.height, 1e-6)
    }

    @Test
    fun `a tap puts a frame around where it was, moved into the photo at its edge`() {
        assertArea(0.46, 0.4, 0.08, 0.2, frames.around(Offset(600f, 450f)))
        assertArea(0.0, 0.8, 0.08, 0.2, frames.around(Offset(0f, 900f)))
    }

    @Test
    fun `a tap on a photo that is small puts a smaller frame`() {
        val small = FaceFrames(Rect(0f, 0f, 90f, 120f), least = 20f, tapped = Size(80f, 100f))
        assertArea(0.5 - 1 / 6.0, 0.5 - 0.15625, 1 / 3.0, 0.3125, small.around(Offset(45f, 60f)))
    }

    @Test
    fun `a frame is drawn in any direction, no smaller than it may be and no further than the photo`() {
        assertArea(0.1, 0.2, 0.2, 0.4, frames.between(Offset(400f, 500f), Offset(200f, 300f)))
        assertArea(0.1, 0.2, 0.02, 0.04, frames.between(Offset(200f, 300f), Offset(201f, 301f)))
        assertArea(0.5, 0.0, 0.5, 0.5, frames.between(Offset(600f, 450f), Offset(5000f, -5000f)))
    }

    @Test
    fun `a frame moves with the finger up to the edge`() {
        assertArea(0.5, 0.5, 0.2, 0.2, frames.dragged(face, Grip.Whole, Offset(100f, 50f)))
        assertArea(0.8, 0.0, 0.2, 0.2, frames.dragged(face, Grip.Whole, Offset(900f, -900f)))
    }

    @Test
    fun `a corner moves while the one across stays, and cannot pass it`() {
        val first = Grip.Corner(end = false, foot = false)
        val last = Grip.Corner(end = true, foot = true)
        assertArea(0.3, 0.2, 0.3, 0.4, frames.dragged(face, first, Offset(-100f, -100f)))
        assertArea(0.58, 0.56, 0.02, 0.04, frames.dragged(face, first, Offset(900f, 900f)))
        assertArea(0.0, 0.0, 0.6, 0.6, frames.dragged(face, first, Offset(-900f, -900f)))
        assertArea(0.4, 0.4, 0.6, 0.6, frames.dragged(face, last, Offset(900f, 900f)))
        assertArea(0.4, 0.4, 0.02, 0.04, frames.dragged(face, last, Offset(-900f, -900f)))
        assertArea(0.4, 0.2, 0.3, 0.4, frames.dragged(face, Grip.Corner(end = true, foot = false), Offset(100f, -100f)))
    }

    @Test
    fun `a corner of a frame somebody drew smaller than a finger can stays where it was`() {
        val tiny = Area(0.99, 0.99, 0.01, 0.01)
        assertArea(0.98, 0.96, 0.02, 0.04, frames.dragged(tiny, Grip.Corner(end = true, foot = true), Offset.Zero))
    }

    @Test
    fun `a frame grows and shrinks around its middle`() {
        assertArea(0.35, 0.3, 0.3, 0.4, frames.grown(face, 100f))
        assertArea(0.425, 0.45, 0.15, 0.1, frames.grown(face, -50f))
        assertArea(0.0, 0.0, 1.0, 1.0, frames.grown(face, 9000f))
        assertEquals(0.02, frames.grown(face, -9000f).width, 1e-6)
    }

    @Test
    fun `a finger takes the nearest corner, the frame by its middle, and nothing beside it`() {
        val frame = Rect(100f, 100f, 200f, 200f)
        assertEquals(Grip.Corner(end = true, foot = false), gripAt(Offset(215f, 90f), frame, reach = 30f))
        assertEquals(Grip.Whole, gripAt(Offset(150f, 140f), frame, reach = 30f))
        assertNull(gripAt(Offset(150f, 240f), frame, reach = 30f))
        val small = Rect(100f, 100f, 120f, 120f)
        assertEquals("not a corner of a small one", Grip.Whole, gripAt(Offset(110f, 111f), small, reach = 30f))
        assertEquals(Grip.Corner(end = false, foot = true), gripAt(Offset(90f, 130f), small, reach = 30f))
    }

    @Test
    fun `a face is cut out with room around it, in a square the photo has`() {
        assertEquals(IntRect(IntOffset(315, 65), IntSize(170, 170)), Area(0.35, 0.2, 0.1, 0.2).square(1000, 500))
        assertEquals(IntRect(IntOffset(0, 330), IntSize(170, 170)), Area(0.0, 0.9, 0.1, 0.1).square(1000, 500))
        assertEquals(
            "all it is high",
            IntRect(IntOffset(250, 0), IntSize(500, 500)),
            Area(0.0, 0.0, 1.0, 1.0).square(1000, 500),
        )
    }
}
