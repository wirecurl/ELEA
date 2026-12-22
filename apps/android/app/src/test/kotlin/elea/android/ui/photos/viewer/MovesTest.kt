package elea.android.ui.photos.viewer

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class MovesTest {
    @Test
    fun `a photo pulled down follows the finger and shrinks, up it is held back`() {
        val pull = Pull.of(Offset(30f, 500f), 2000f)

        assertEquals(Pull(Offset(30f, 500f), 0.5f), pull)
        assertEquals(1f, Pull.of(Offset(0f, 5000f), 2000f).share)
        val up = Pull.of(Offset(0f, -100f), 2000f)
        assertEquals(-30f, up.offset.y, 1e-3f)
        assertEquals(0f, up.share)
        assertEquals(0f, Pull.of(Offset(0f, 100f), 0f).share)
        // About the middle of the room, by 15 percent.
        val moved = pull.move(Rect(0f, 500f, 1000f, 1500f), Size(1000f, 2000f))
        assertEquals(Offset(530f, 1500f), moved.center)
        assertEquals(850f, moved.width, 1e-2f)
    }

    @Test
    fun `far enough or a flick closes the viewer`() {
        assertTrue("far", closes(distance = 301f, speed = 0f, height = 2000f, density = 1f))
        assertFalse("too short", closes(distance = 299f, speed = 0f, height = 2000f, density = 1f))
        assertTrue("a flick", closes(distance = 30f, speed = 500f, height = 2000f, density = 1f))
        assertFalse("a twitch", closes(distance = 20f, speed = 500f, height = 2000f, density = 1f))
        assertFalse("flicked back", closes(distance = 900f, speed = -500f, height = 2000f, density = 1f))
        assertFalse("slower on a finer screen", closes(distance = 90f, speed = 500f, height = 2000f, density = 3f))
    }

    @Test
    fun `a page is moved so that its photo fills the box, whatever the shapes`() {
        val photo = Rect(0f, 750f, 1000f, 1250f)
        val box = Rect(100f, 100f, 300f, 300f)

        val (offset, scale) = fill(photo, box)

        assertEquals("the height decides, the sides are cropped", 0.4f, scale)
        assertEquals(box.center, photo.center * scale + offset)
        assertEquals("at rest nothing moves", Offset.Zero to 1f, fill(photo, photo))
        assertEquals("nothing to show yet", Offset.Zero to 1f, fill(Rect.Zero, box))
    }
}
