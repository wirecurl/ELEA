package elea.android.ui.photos.viewer

import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.ImageBitmapConfig
import androidx.compose.ui.graphics.colorspace.ColorSpace
import androidx.compose.ui.graphics.colorspace.ColorSpaces
import elea.core.PhotoEdit
import elea.core.PhotoSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class OriginalLookTest {
    private class Image(
        override val width: Int,
    ) : ImageBitmap {
        override val height = 100
        override val colorSpace: ColorSpace = ColorSpaces.Srgb
        override val hasAlpha = false
        override val config = ImageBitmapConfig.Argb8888

        override fun readPixels(
            buffer: IntArray,
            startX: Int,
            startY: Int,
            width: Int,
            height: Int,
            bufferOffset: Int,
            stride: Int,
        ) = error("nobody reads it")

        override fun prepareToDraw() = Unit
    }

    private val preview = Image(100)
    private val look = OriginalLook().apply { exists = true }

    @Test
    fun `shows for as long as a finger holds the photo`() {
        look.take(preview)
        assertNull("not before", look.shown)

        look.hold()
        assertEquals(preview, look.shown)
        assertEquals(OriginalNote.SHOWN, look.note)
        look.letGo()
        assertNull(look.shown)
        assertNull(look.note)
    }

    @Test
    fun `switched to it stays until switched back, whatever else is tapped`() {
        look.take(preview)
        look.toggle()
        look.letGo()
        assertTrue(look.isOn)
        look.toggle()
        assertFalse(look.isOn)
    }

    @Test
    fun `a finger on the original that is there to stay ends nothing`() {
        look.take(preview)
        look.toggle()
        look.hold()
        look.letGo()
        assertTrue(look.isOn)
    }

    @Test
    fun `ends when something is done to the photo`() {
        look.take(preview)
        look.hold()
        look.end()
        assertNull(look.shown)
        assertNull(look.original)
        look.letGo()
        assertFalse(look.isOn)
    }

    @Test
    fun `is measured by its preview, also in full`() {
        look.take(preview)
        assertNull("not shown", look.original)
        look.toggle()
        look.takeFull(Image(4000))
        assertEquals(Original(PhotoSize(100, 100), PhotoEdit.NONE), look.original)
    }

    @Test
    fun `what shows stays until the original is there`() {
        look.toggle()
        assertNull(look.shown)
        assertEquals(OriginalNote.LOADING, look.note)
        look.take(preview)
        assertEquals(preview, look.shown)
    }

    @Test
    fun `a photo that shows as it was taken says so, however short the press`() {
        look.exists = false
        look.hold()
        look.letGo()
        assertFalse(look.isOn)
        assertEquals(OriginalNote.SAME, look.note)
        look.quiet()
        assertNull(look.note)
    }

    @Test
    fun `one that cannot be loaded says so and is asked for again the next time`() {
        look.take(null)
        assertNull("nobody asked", look.note)
        look.hold()
        assertEquals("tried again", 1 to OriginalNote.LOADING, look.tries to look.note)
        look.take(null)
        look.letGo()
        assertEquals("there to be read", OriginalNote.FAILED, look.note)
        look.quiet()
        assertFalse(look.isOn)
    }

    @Test
    fun `looks for more detail only while it shows larger than its preview`() {
        assertFalse(look.lacksDetail(400f))
        look.take(preview)
        assertFalse("not shown", look.lacksDetail(400f))
        look.toggle()
        assertFalse(look.lacksDetail(100f))
        assertTrue(look.lacksDetail(101f))
        val full = Image(4000)
        look.takeFull(full)
        assertEquals(full, look.shown)
        assertFalse(look.lacksDetail(5000f))
    }
}
