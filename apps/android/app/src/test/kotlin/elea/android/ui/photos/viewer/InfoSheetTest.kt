package elea.android.ui.photos.viewer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class InfoSheetTest {
    @Test
    fun `a camera is called what people call it`() {
        assertEquals("Canon EOS R6", cameraName("Canon", "Canon EOS R6"))
        assertEquals("Apple iPhone 16", cameraName("Apple", "iPhone 16"))
        assertEquals("NIKON Z 6", cameraName("Nikon", "NIKON Z 6"))
        assertEquals("Pixel 9", cameraName(null, "Pixel 9"))
        assertEquals("Leica", cameraName("Leica", null))
        assertNull(cameraName(null, null))
    }

    @Test
    fun `an offset is written in hours and minutes`() {
        assertEquals(
            listOf("UTC+00:00", "UTC+02:00", "UTC−05:30", "UTC+05:45"),
            listOf(0, 7200, -19800, 20700).map(::formatOffset),
        )
    }
}
