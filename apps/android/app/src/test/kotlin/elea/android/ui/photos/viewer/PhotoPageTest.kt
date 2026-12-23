package elea.android.ui.photos.viewer

import androidx.compose.ui.geometry.Rect
import org.junit.Assert.assertEquals
import org.junit.Test

class PhotoPageTest {
    private val place = Rect(0f, 100f, 300f, 500f)

    @Test
    fun `a picture of another shape is not distorted, and one of the photo's shape fills its place`() {
        assertEquals(place, place.holding(1536, 2048))
        assertEquals("rounding", place, place.holding(383, 512))
        assertEquals(Rect(0f, 187.5f, 300f, 412.5f), place.holding(2048, 1536))
        assertEquals(Rect(100f, 100f, 200f, 500f), place.holding(512, 2048))
    }

    @Test
    fun `a tiny picture that stands in fills the place whatever its shape`() {
        assertEquals(place, place.holding(32, 32))
    }
}
