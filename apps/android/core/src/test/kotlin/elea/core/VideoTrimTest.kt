package elea.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class VideoTrimTest {
    @Test
    fun `leaves a second of a video, or all of a shorter one`() {
        assertTrue(VideoTrim(0, 10_000).isValidFor(10_000))
        assertTrue(VideoTrim(9_000, 10_000).isValidFor(10_000))
        assertFalse("less than a second", VideoTrim(9_001, 10_000).isValidFor(10_000))
        assertFalse("after the end", VideoTrim(0, 10_001).isValidFor(10_000))
        assertFalse(VideoTrim(-1, 5_000).isValidFor(10_000))
        assertFalse("backwards", VideoTrim(6_000, 5_000).isValidFor(10_000))
        assertTrue(VideoTrim(0, 700).isValidFor(700))
        assertFalse(VideoTrim(1, 700).isValidFor(700))
        assertFalse(VideoTrim(0, 0).isValidFor(0))
    }

    @Test
    fun `is the whole only from beginning to end`() {
        assertTrue(VideoTrim.whole(700).isWhole(700))
        assertFalse(VideoTrim(0, 699).isWhole(700))
        assertFalse(VideoTrim(1, 700).isWhole(700))
    }

    @Test
    fun `its ends stop at each other and at those of the video`() {
        val part = VideoTrim(2_000, 5_000)
        assertEquals(VideoTrim(0, 5_000), part.startingAt(-300, 10_000))
        assertEquals(VideoTrim(4_000, 5_000), part.startingAt(4_900, 10_000))
        assertEquals(VideoTrim(2_000, 10_000), part.endingAt(12_000, 10_000))
        assertEquals(VideoTrim(2_000, 3_000), part.endingAt(0, 10_000))
        assertEquals("a shorter video stays whole", VideoTrim(0, 700), VideoTrim(0, 700).startingAt(300, 700))
        assertEquals(VideoTrim(0, 700), VideoTrim(0, 700).endingAt(300, 700))
    }
}
