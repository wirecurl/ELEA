package elea.android.ui.photos.viewer

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class DisplaySwitchTest {
    @Test
    fun `a format is called what people call it`() {
        assertEquals("JPEG", formatOf("image/jpeg"))
        assertEquals("HEIC", formatOf("image/heic"))
        assertEquals("HEIC", formatOf("image/heif"))
        assertEquals("AVIF", formatOf("image/avif"))
        assertNull(formatOf("image"))
        assertNull(formatOf(null))
    }
}
