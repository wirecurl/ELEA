package elea.android.ui.photos.edit

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import elea.engine.Channel
import elea.engine.Colour
import elea.engine.CurvePoint
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ToneCurveTest {
    /** Two pixels for each step of a value, with a margin of 10. */
    private val place = CurvePlace(Size(530f, 275f), margin = 10f)
    private val points = listOf(CurvePoint(0.0, 0.0), CurvePoint(100.0, 150.0), CurvePoint(255.0, 255.0))

    @Test
    fun `dark is at the left and at the bottom, and a place leads back to its point`() {
        assertEquals(listOf(Offset(10f, 265f), Offset(210f, 115f), Offset(520f, 10f)), points.map(place::of))
        val back = place.pointAt(Offset(210f, 115f))
        assertEquals(100.0, back.x, 1e-4)
        assertEquals(150.0, back.y, 1e-4)
    }

    @Test
    fun `a finger takes the closest point, unless it is far from all`() {
        assertEquals(1, place.nearest(points, Offset(215f, 120f), reach = 20f))
        assertEquals(2, place.nearest(points, Offset(530f, 0f), reach = 20f))
        assertNull(place.nearest(points, Offset(300f, 200f), reach = 20f))
    }

    @Test
    fun `a finger holds the point it is on or gets a new one, unless there is no room`() {
        val bent = checkNotNull(Colour.PLAIN.withPoint(Channel.RED, points[1]))
        val on = checkNotNull(place.heldAt(Offset(212f, 117f), bent, Channel.RED, reach = 20f))
        assertEquals(bent to 1, on.colour to on.index)
        val beside = checkNotNull(place.heldAt(Offset(310f, 65f), bent, Channel.RED, reach = 20f))
        assertEquals(2, beside.index)
        assertEquals(
            points.toMutableList().apply { add(2, CurvePoint(150.0, 200.0)) },
            beside.colour.curve(Channel.RED),
        )
        assertNull("right below another", place.heldAt(Offset(212f, 200f), bent, Channel.RED, reach = 20f))
    }
}
