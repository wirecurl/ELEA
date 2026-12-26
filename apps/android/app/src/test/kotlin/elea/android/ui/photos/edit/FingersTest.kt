package elea.android.ui.photos.edit

import androidx.compose.ui.geometry.Offset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class FingersTest {
    private val at = Offset(300f, 300f)

    /** What the fingers did, in the order they did it. */
    private val done = mutableListOf<String>()
    private var hasStroke = true

    private inner class Drawn : Stroke {
        override fun begin(at: Offset) {
            done += "begin"
        }

        override fun move(
            to: Offset,
            isSure: Boolean,
        ) {
            done += if (isSure) "sure" else "move"
        }

        override fun end() {
            done += "end"
        }

        override fun cancel() {
            done += "cancel"
        }
    }

    private val fingers =
        Fingers(
            object : Touches {
                override fun stroke(at: Offset): Stroke? = if (hasStroke) Drawn() else null

                override fun hold(isHeld: Boolean) {
                    done += if (isHeld) "hold" else "let go"
                }

                override fun pinch(
                    centre: Offset,
                    distance: Offset,
                    factor: Float,
                ) = Unit
            },
            at,
            time = 1000,
            slop = 20f,
        )

    @Test
    fun `a finger that lies still holds the photo after a while`() {
        assertEquals(HOLD, fingers.patience(1000))
        fingers.move(at + Offset(2f, 1f), 1, 1100)
        assertEquals("a trembling one lies still", HOLD - 100, fingers.patience(1100))
        assertEquals(0, fingers.patience(5000))
        fingers.hold()
        fingers.move(at + Offset(200f, 0f), 1, 2000)
        assertEquals("and goes on doing so", listOf("hold"), done)
        fingers.leave(isLost = false)
        assertEquals(listOf("hold", "let go"), done)
    }

    @Test
    fun `however slowly a swipe begins, the photo is not held before`() {
        // 25 pixels a second, of which it takes 20 to be a swipe.
        var now = 1000L
        while (fingers.isOpen) {
            now += 10
            fingers.move(at + Offset((now - 1000) * 0.025f, 0f), 1, now)
            if (fingers.isOpen) assertTrue("at $now", fingers.patience(now) > 0)
        }
        assertEquals(listOf("begin", "move"), done)
        assertTrue("later than one that lies still", now - 1000 > 3 * HOLD)
    }

    @Test
    fun `a swipe stays one, also when it rests`() {
        fingers.move(at + Offset(0f, 21f), 1, 1050)
        fingers.move(at, 1, 5000)
        fingers.leave(isLost = false)
        assertEquals(listOf("begin", "move", "sure", "end"), done)
    }

    @Test
    fun `a swipe just before the second finger landed was none`() {
        fingers.move(at + Offset(30f, 0f), 1, 1100)
        fingers.move(at + Offset(60f, 0f), 2, 1100 + TOGETHER - 1)
        assertEquals(listOf("begin", "move", "cancel"), done)
        fingers.move(at + Offset(500f, 0f), 1, 3000)
        fingers.leave(isLost = false)
        assertEquals("the finger that is left draws nothing", listOf("begin", "move", "cancel"), done)
    }

    @Test
    fun `one that lasted longer stays as it was when the second finger lands`() {
        fingers.move(at + Offset(30f, 0f), 1, 1100)
        fingers.move(at + Offset(60f, 0f), 2, 1100 + TOGETHER)
        fingers.move(at + Offset(90f, 0f), 2, 2000)
        assertEquals(listOf("begin", "move", "end"), done)
    }

    @Test
    fun `a swipe the system takes for itself was none, however long it lasted`() {
        fingers.move(at + Offset(30f, 0f), 1, 1100)
        fingers.move(at + Offset(90f, 0f), 1, 2000)
        fingers.leave(isLost = true)
        assertEquals(listOf("begin", "move", "sure", "cancel"), done)
    }

    @Test
    fun `two fingers take a photo over that is held`() {
        fingers.hold()
        fingers.move(at, 2, 2000)
        assertEquals(listOf("hold", "let go"), done)
    }

    @Test
    fun `without anything to turn a swipe does nothing, and is no tap`() {
        hasStroke = false
        fingers.move(at + Offset(30f, 0f), 1, 1100)
        fingers.move(at + Offset(90f, 0f), 1, 2000)
        assertFalse(fingers.isOpen)
        fingers.leave(isLost = false)
        assertEquals(emptyList<String>(), done)
    }
}
