package elea.android.ui.photos.edit

import androidx.compose.animation.core.animate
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
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.Zoom
import elea.android.ui.theme.Motion

/** From here on it is worth a zoom to see each pixel of the photo as one of the screen. */
private const val WORTH = 1.25f

/** How far an editor enlarges what the crop leaves of the photo. While that is cropped all of it shows. */
@Stable
internal class StageZoom(
    zoom: Zoom = Zoom(),
) {
    private var wanted by mutableStateOf(zoom)
    private val moves = MutatorMutex()

    /** What part of it applies, from 0 to 1. */
    var share by mutableFloatStateOf(1f)

    /** Where the photo of [state] is, which has to have a room. */
    fun placementOf(state: EditorState): Placement {
        val rest = state.placement
        if (wanted.isFit || share == 0f || state.room.isEmpty) return rest
        val crop = state.draft.crop
        // An undo can change the crop under it.
        val place = state.frame.run { place(clamp(wanted)) }.translate(state.room.topLeft)
        val scale = (place.width / crop.width).toFloat()
        val whole = Placement(scale, place.topLeft - Offset(crop.left.toFloat(), crop.top.toFloat()) * scale)
        return if (share == 1f) whole else Placement.between(rest, whole, share)
    }

    /** Stops what moves on its own, since a finger is on it. */
    suspend fun hold() = moves.mutate {}

    /** Has the photo follow two fingers around [centre]. */
    fun pinch(
        state: EditorState,
        centre: Offset,
        distance: Offset,
        factor: Float,
    ) {
        val frame = state.frame
        wanted = frame.pan(frame.zoomAt(frame.clamp(wanted), factor, centre - state.room.topLeft), distance)
    }

    /** Goes to where a pixel of the photo is one of the screen, with what is at [point] staying there, or back. */
    suspend fun toggle(
        state: EditorState,
        point: Offset,
    ) = moves.mutate {
        val frame = state.frame
        val from = frame.clamp(wanted)
        val whole = 1 / Placement.of(state.draft.crop, state.room).scale
        val target = frame.toggle(from, point - state.room.topLeft, if (whole < WORTH) Frame.CLOSE_UP else whole)
        val (start, end) = frame.place(from) to frame.place(target)
        animate(0f, 1f, animationSpec = Motion.control()) { value, _ ->
            wanted = frame.zoomOf(lerp(start, end, value))
        }
        wanted = target
    }

    companion object {
        val Saver: Saver<StageZoom, Any> =
            listSaver(
                save = { listOf(it.wanted.scale, it.wanted.x, it.wanted.y) },
                restore = { (scale, x, y) -> StageZoom(Zoom(scale, x, y)) },
            )
    }
}

private val EditorState.frame: Frame
    get() = Frame(room.width, room.height, (draft.crop.width / draft.crop.height).toFloat())
