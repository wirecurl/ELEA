package elea.android.ui.photos.viewer

import elea.core.VideoTrim
import elea.store.VideoExtent
import org.junit.Assert.assertEquals
import org.junit.Test

class PlaybackTest {
    private val whole = VideoExtent()
    private val part = VideoExtent(VideoTrim(2_000, 6_000))

    @Test
    fun `goes on at the same picture when another part shows`() {
        assertEquals(1_000, part.placeOf(3_000, whole))
        assertEquals(3_000, whole.placeOf(1_000, part))
        assertEquals("to its very end", 4_000, part.placeOf(6_000, whole))
        assertEquals(500, VideoExtent(VideoTrim(3_000, 9_000)).placeOf(1_500, part))
    }

    @Test
    fun `begins anew when the picture no longer shows`() {
        assertEquals(0, part.placeOf(1_999, whole))
        assertEquals(0, part.placeOf(6_001, whole))
    }
}
