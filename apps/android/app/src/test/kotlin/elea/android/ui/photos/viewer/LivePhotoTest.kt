package elea.android.ui.photos.viewer

import elea.media.Clip
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LivePhotoTest {
    @Test
    fun `plays for as long as a finger holds it`() {
        val live = LivePhoto()
        assertFalse(live.isAwake)

        live.hold()
        assertTrue(live.plays)
        live.letGo()
        assertFalse(live.plays)
        assertTrue("keeps its player for the next time", live.isAwake)
    }

    @Test
    fun `a tap does not end what was asked for once`() {
        val live = LivePhoto()
        live.play()
        live.letGo()
        assertTrue(live.plays)

        live.stop()
        assertFalse(live.plays)
    }

    @Test
    fun `a finger that still holds it when it ends leaves the next time alone`() {
        val live = LivePhoto()
        live.hold()
        live.stop()
        live.play()
        live.letGo()
        assertTrue(live.plays)
    }

    @Test
    fun `reads of a clip stay within it`() {
        val clip = Clip(offset = 1000, length = 300)
        assertEquals(clip, clip.part(0, null))
        assertEquals(Clip(1100, 200), clip.part(100, null))
        assertEquals(Clip(1100, 50), clip.part(100, 50))
        assertEquals("not into what follows it", Clip(1299, 1), clip.part(299, 500))
        assertNull(clip.part(300, null))
        assertNull(clip.part(900, 5))
    }
}
