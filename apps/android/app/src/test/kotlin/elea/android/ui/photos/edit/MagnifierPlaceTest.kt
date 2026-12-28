package elea.android.ui.photos.edit

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import elea.engine.Pixels
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MagnifierPlaceTest {
    private val space = MagnifierSpace(most = 240f, edge = 12f, apart = 20f, finger = 36f)
    private val stage = Size(400f, 500f)

    /** What it enlarges of a photo that is shown at [part] of its pixels. */
    private fun around(
        spot: Offset,
        box: Rect,
        part: Float,
    ) = Rect(spot, box.width * part / 2)

    @Test
    fun `it lies on the stage and never over what it enlarges`() {
        for (part in listOf(0.05f, 0.2f, 0.5f, 0.9f)) {
            for (x in 0..400 step 20) {
                for (y in 0..500 step 20) {
                    val spot = Offset(x.toFloat(), y.toFloat())
                    val box = checkNotNull(space.boxFor(spot, stage, part)) { "$spot at $part" }
                    assertTrue(
                        "$box",
                        box.left >= 11.9f && box.top >= 11.9f && box.right <= 388.1f && box.bottom <= 488.1f,
                    )
                    val near = around(spot, box, part).inflate(space.apart - 0.1f)
                    assertFalse("$box for $spot at $part", box.overlaps(near))
                }
            }
        }
    }

    @Test
    fun `it is as large as there is room for on the side with the most of it`() {
        val left = checkNotNull(space.boxFor(Offset(380f, 250f), stage, part = 0.1f))
        assertEquals("the whole of it", 240f, left.width, 0.1f)
        assertTrue(left.right < 380)
        assertEquals("at the height of the spot", 250f, left.center.y, 0.1f)
        val below = checkNotNull(space.boxFor(Offset(200f, 20f), stage, part = 0.1f))
        assertTrue(below.top > 20)
        assertTrue(
            "less where there is less room",
            checkNotNull(space.boxFor(Offset(200f, 250f), stage, 0.1f)).width < 220,
        )
    }

    @Test
    fun `it makes way for a finger only where that would be over it`() {
        val spot = Offset(380f, 250f)
        val rest = checkNotNull(space.boxFor(spot, stage, part = 0.1f))
        assertEquals(rest, space.boxFor(spot, stage, part = 0.1f, finger = 480f))
        for (finger in 140..360 step 10) {
            val box = checkNotNull(space.boxFor(spot, stage, part = 0.1f, finger.toFloat()))
            assertTrue("$box and a finger at $finger", box.bottom <= finger - 35.9f || box.top >= finger + 35.9f)
            assertFalse(box.overlaps(around(spot, box, 0.1f)))
        }
    }

    @Test
    fun `without room there is none`() {
        assertNull(space.boxFor(Offset(20f, 20f), Size(40f, 40f), part = 0.5f))
        assertNull(space.boxFor(Offset.Zero, Size.Zero, part = 0.5f))
    }

    /** Grey, but for stripes in one part of it. */
    private fun striped(stripes: Rect): Pixels {
        val (width, height) = 200 to 100
        val bytes = ByteArray(width * height * 4)
        for (row in 0 until height) {
            for (column in 0 until width) {
                val isStriped = stripes.contains(Offset(column.toFloat(), row.toFloat()))
                bytes
                    .fill(
                        if (isStriped && column % 2 == 0) -1 else 100,
                        (row * width + column) * 4,
                        (row * width + column) * 4 + 4,
                    )
            }
        }
        return Pixels(width, height, bytes)
    }

    private val whole = Rect(0f, 0f, 2000f, 1000f)
    private val way = { at: Offset -> Offset(at.x / 2000, at.y / 1000) }

    @Test
    fun `it begins where the photo has contrast`() {
        val stripes = Rect(140f, 20f, 170f, 45f)
        val place = striped(stripes).contrastPlace(whole, way)
        assertTrue("$place", stripes.contains(Offset(place.x * 200, place.y * 100)))
    }

    @Test
    fun `what does not show is no place to begin at`() {
        val place = striped(Rect(0f, 0f, 40f, 40f)).contrastPlace(Rect(1000f, 0f, 2000f, 1000f), way)
        assertEquals("the middle of what shows", Offset(0.75f, 0.5f), place)
    }

    @Test
    fun `on an even photo it begins in the middle, also on a tiny one`() {
        assertEquals(Offset(0.5f, 0.5f), striped(Rect.Zero).contrastPlace(whole, way))
        assertEquals(Offset(0.5f, 0.5f), Pixels(1, 1, ByteArray(4)).contrastPlace(whole, way))
    }
}
