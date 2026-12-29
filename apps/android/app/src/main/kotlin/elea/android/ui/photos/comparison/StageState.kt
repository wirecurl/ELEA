package elea.android.ui.photos.comparison

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector2D
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateDecay
import androidx.compose.animation.splineBasedDecay
import androidx.compose.foundation.MutatorMutex
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.unit.Density
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.Zoom
import elea.android.ui.theme.Motion

/** What fingers do to the photos of a comparison: enlarge and move them all at once, and turn to the next ones. */
@Stable
internal class StageState(
    zoom: Zoom = Zoom(),
) {
    /** How all of them are shown, in the frame of the photo that was touched last. */
    var zoom by mutableStateOf(zoom)
        private set

    /** From one screen of photos to the next, in pixels. */
    var width = 0f

    /** How far those on the screen are pushed aside. */
    var push by mutableFloatStateOf(0f)
        private set

    /** Those that leave the screen, on its left or right as the sign says, until they are gone. */
    var leaving: Leaving? by mutableStateOf(null)
        private set

    data class Leaving(
        val side: Int,
        val keys: List<Long>,
    )

    /** Only one thing moves them at a time, the last one that wants to. */
    private val moves = MutatorMutex()

    /** Stops what moves on its own, since a finger is on it. */
    suspend fun hold() = moves.mutate {}

    fun pinch(
        frame: Frame,
        centre: Offset,
        distance: Offset,
        factor: Float,
    ) {
        zoom = frame.pan(frame.zoomAt(frame.clamp(zoom), factor, centre), distance)
    }

    /** Enlarges what is under [point] of a [frame], or shows all of the photos again. */
    suspend fun toggleZoom(
        frame: Frame,
        point: Offset,
    ) = moves.mutate {
        val before = frame.clamp(zoom)
        val from = frame.place(before)
        val target = frame.toggle(before, point)
        val to = frame.place(target)
        animate(0f, 1f, animationSpec = Motion.control()) { value, _ -> zoom = frame.zoomOf(lerp(from, to, value)) }
        zoom = target
    }

    /** Lets enlarged photos slide on at [velocity]. */
    suspend fun fling(
        frame: Frame,
        velocity: Offset,
        density: Density,
    ) = moves.mutate {
        var last = Offset.Zero
        Animatable<Offset, AnimationVector2D>(last, Offset.VectorConverter)
            .animateDecay(velocity, splineBasedDecay(density)) {
                zoom = frame.pan(frame.clamp(zoom), value - last)
                last = value
            }
    }

    fun pushTo(distance: Float) {
        push = distance
    }

    /**
     * Lets others take the place of those on the screen, which [leaving] tells: at once, so that a finger that comes too
     * soon finds them there, though they still have to come all the way.
     */
    suspend fun turn(
        leaving: Leaving,
        show: () -> Unit,
    ) = moves.mutate {
        show()
        this.leaving = leaving
        settle(push - leaving.side * width)
    }

    /** Lets those that were pushed aside go back to their place. */
    suspend fun release() = moves.mutate { settle(push) }

    private suspend fun settle(from: Float) {
        push = from
        animate(from, 0f, animationSpec = Motion.control()) { value, _ -> push = value }
        leaving = null
    }

    companion object {
        val Saver: Saver<StageState, Any> =
            listSaver(
                save = { state -> state.zoom.run { listOf(scale, x, y) } },
                restore = { (scale, x, y) -> StageState(Zoom(scale, x, y)) },
            )
    }
}
