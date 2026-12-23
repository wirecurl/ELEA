package elea.android.ui.photos.viewer

import androidx.compose.ui.Alignment
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import org.junit.Assert.assertEquals
import org.junit.Test

class FaceEditorTest {
    private val upright = Size(1000f, 2000f)
    private val wide = Size(2000f, 1000f)

    private fun frame(
        x: Float,
        y: Float,
    ) = Rect(Offset(x, y), Size(100f, 100f))

    @Test
    fun `the bar makes way for the frame`() {
        assertEquals(Alignment.BottomCenter, clearCorner(null, upright, height = 300))
        assertEquals(Alignment.BottomCenter, clearCorner(frame(400f, 100f), upright, height = 300))
        assertEquals(Alignment.TopCenter, clearCorner(frame(400f, 1700f), upright, height = 300))
        assertEquals(Alignment.BottomEnd, clearCorner(null, wide, height = 300))
        assertEquals(Alignment.BottomEnd, clearCorner(frame(100f, 800f), wide, height = 300))
        assertEquals(Alignment.BottomStart, clearCorner(frame(1700f, 100f), wide, height = 300))
    }

    @Test
    fun `it stays at the foot where the frame is in the way at both ends`() {
        val large = Rect(0f, 100f, 1000f, 1900f)
        assertEquals(Alignment.BottomCenter, clearCorner(large, upright, height = 300))
    }
}
