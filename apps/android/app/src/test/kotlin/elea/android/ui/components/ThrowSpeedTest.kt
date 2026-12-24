package elea.android.ui.components

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputChange
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class ThrowSpeedTest {
    private val speed = ThrowSpeed()

    private fun finger(
        time: Long,
        x: Float,
        id: Long = 0,
        pressed: Boolean = true,
    ) = PointerInputChange(
        id = PointerId(id),
        uptimeMillis = time,
        position = Offset(x, 0f),
        pressed = pressed,
        pressure = 1f,
        previousUptimeMillis = time,
        previousPosition = Offset(x, 0f),
        previousPressed = true,
        isInitiallyConsumed = false,
    )

    private fun follow(vararg fingers: PointerInputChange) = speed.follow(PointerEvent(fingers.toList()))

    /** Moves a finger 2 pixels a millisecond from the start until [end] and says where it is then. */
    private fun move(end: Long): Float {
        for (time in 0..end step 8) follow(finger(time, time * 2f))
        return end * 2f
    }

    private fun velocity() = speed.velocity(FASTEST)

    @Test
    fun `a finger that lets go as it moves throws`() {
        val x = move(end = 80)
        follow(finger(84, x, pressed = false))
        assertEquals(2000f, velocity().x, 1f)
        assertEquals(0f, velocity().y, 0f)
    }

    @Test
    fun `a finger that rested before it let go throws nothing`() {
        val x = move(end = 80)
        follow(finger(600, x, pressed = false))
        assertEquals(Offset.Zero, velocity())
    }

    @Test
    fun `only what came after a rest counts`() {
        val x = move(end = 80)
        for (time in 600L..680L step 8) follow(finger(time, x - (time - 600)))
        assertEquals(-1000f, velocity().x, 1f)
    }

    @Test
    fun `the last finger of a pinch throws nothing`() {
        for (time in 0L..80L step 8) follow(finger(time, 300f - time), finger(time, 500f + time, id = 1))
        follow(finger(84, 220f), finger(84, 580f, id = 1, pressed = false))
        for (x in listOf(229.1f, 235.5f, 244.6f)) follow(finger(85, x))
        follow(finger(86, 244.6f, pressed = false))
        assertEquals(Offset.Zero, velocity())
    }

    @Test
    fun `a finger that goes on after a pinch throws`() {
        follow(finger(0, 900f), finger(0, 500f, id = 1))
        move(end = 80)
        assertEquals(2000f, velocity().x, 1f)
    }

    @Test
    fun `several positions within a millisecond are no endless speed`() {
        follow(finger(0, 500f))
        for (x in listOf(509.1f, 515.6f, 524.7f)) follow(finger(21, x))
        assertTrue(velocity().getDistance() < 2000f)
    }

    @Test
    fun `is never faster than it may be`() {
        for (time in 0L..80L step 8) follow(finger(time, time * -100f))
        assertEquals(Offset(-FASTEST, 0f), velocity())
    }

    @Test
    fun `without a finger there is no speed`() = assertEquals(Offset.Zero, velocity())

    private companion object {
        const val FASTEST = 24_000f
    }
}
