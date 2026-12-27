package elea.engine

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.hypot

class LevelTest {
    /** Upright bars as a camera sees them that looks up and is turned a little. */
    private fun bars(): Pixels {
        val (width, height) = 800 to 600
        val half = hypot(width / 2.0, height / 2.0)
        val bytes = ByteArray(width * height * 4) { -1 }
        for (y in 0 until height) {
            for (x in 0 until width) {
                val (across, down) = (x - width / 2) / half to (y - height / 2) / half
                val foot = (across + 0.03 * down) / (1 + 0.15 * down)
                val bright = if ((foot * 8).mod(1.0) < 0.5) 200 else 60
                bytes.fill(bright.toByte(), (y * width + x) * 4, (y * width + x) * 4 + 3)
            }
        }
        return Pixels(width, height, bytes)
    }

    @Test
    fun `lines tell how a photo has to be turned and tilted, as it is mirrored`() {
        val found = checkNotNull(Level.of(bars(), mirrored = false, quarterTurns = 0))
        assertTrue("$found", found.straighten > 0.5 || found.straighten < -0.5)
        assertTrue("$found", found.tilt.vertical > 5 || found.tilt.vertical < -5)
        val mirrored = checkNotNull(Level.of(bars(), mirrored = true, quarterTurns = 0))
        assertEquals(-found.straighten, mirrored.straighten, 0.11)
        assertEquals(found.tilt.vertical, mirrored.tilt.vertical, 1.0)
    }

    @Test
    fun `a plain photo tells nothing, and one without its pixels is refused`() {
        assertNull(Level.of(Pixels(400, 300, ByteArray(400 * 300 * 4)), mirrored = false, quarterTurns = 0))
        val broken = Pixels(400, 300, ByteArray(8))
        assertThrows(RuntimeException::class.java) { Level.of(broken, mirrored = false, quarterTurns = 0) }
    }
}
