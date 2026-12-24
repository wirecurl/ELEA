package elea.android.ui.components

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.PointerEvent
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.unit.Velocity

/** Measures how fast a finger moves something when it lets go, which then slides on. */
internal class ThrowSpeed {
    private val tracker = VelocityTracker()

    /** When the movement that is measured began and where it has come to, in milliseconds. */
    private var began = 0L
    private var latest: Long? = null

    fun follow(event: PointerEvent) {
        val finger = event.changes.singleOrNull { it.pressed || it.previousPressed }
        when {
            // Two fingers throw nothing, nor does the one that is left while the other goes.
            finger == null -> {
                restart()
            }

            finger.pressed -> {
                finger.historical.forEach { moved(it.uptimeMillis, it.position) }
                moved(finger.uptimeMillis, finger.position)
            }

            else -> {
                if (hasRested(finger.uptimeMillis)) restart()
            }
        }
    }

    /** In pixels a second, at most [fastest] in each direction; none when the finger rested or hardly touched. */
    fun velocity(fastest: Float): Offset {
        if ((latest ?: return Offset.Zero) - began < SHORTEST) return Offset.Zero
        val (x, y) = tracker.calculateVelocity(Velocity(fastest, fastest))
        return Offset(x, y)
    }

    private fun moved(
        time: Long,
        position: Offset,
    ) {
        if (hasRested(time)) restart()
        val before = latest ?: (time - APART).also { began = time }
        if (time - before < APART) return
        latest = time
        tracker.addPosition(time, position)
    }

    /** A finger that rests sends nothing. */
    private fun hasRested(time: Long) = latest?.let { time - it > REST } == true

    private fun restart() {
        tracker.resetTracking()
        latest = null
    }

    private companion object {
        /** The tracker takes several positions within a millisecond for an endless speed. 240 Hz are 4 ms. */
        const val APART = 4L

        /** Longer than the last finger stays after a pinch, shorter than any throw. */
        const val SHORTEST = 20L

        const val REST = 40L
    }
}
