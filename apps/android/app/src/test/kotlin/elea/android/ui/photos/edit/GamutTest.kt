package elea.android.ui.photos.edit

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class GamutTest {
    @Test
    fun `a space is wide by its primaries, whatever white they are given for`() {
        assertFalse("sRGB", areWide(floatArrayOf(0.64f, 0.33f, 0.3f, 0.6f, 0.15f, 0.06f)))
        assertFalse("sRGB under D50", areWide(floatArrayOf(0.6484f, 0.3309f, 0.3212f, 0.5979f, 0.1559f, 0.0661f)))
        assertTrue("Display P3", areWide(floatArrayOf(0.68f, 0.32f, 0.265f, 0.69f, 0.15f, 0.06f)))
        assertTrue(
            "Display P3 as libvips writes it",
            areWide(floatArrayOf(0.6810919f, 0.31890813f, 0.28456494f, 0.6746725f, 0.15605202f, 0.06611295f)),
        )
        assertTrue("Adobe RGB", areWide(floatArrayOf(0.64f, 0.33f, 0.21f, 0.71f, 0.15f, 0.06f)))
    }
}
