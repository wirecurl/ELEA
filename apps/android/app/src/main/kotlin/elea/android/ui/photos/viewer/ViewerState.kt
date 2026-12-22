package elea.android.ui.photos.viewer

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector2D
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.tween
import androidx.compose.animation.splineBasedDecay
import androidx.compose.foundation.MutatorMutex
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.unit.Density
import elea.android.ui.photos.StandardEasing
import elea.android.ui.photos.indexNear
import elea.store.Timeline

/** What the viewer shows and how: which asset, enlarged how far, and whether it is on its way in or out. */
@Stable
internal class ViewerState(
    key: Long? = null,
    private var takenAt: Long = 0,
    controls: Boolean = true,
) {
    /** The asset shown; null while the viewer is closed. */
    var key: Long? by mutableStateOf(key)
        private set

    /** From 0 in its tile to 1 in the viewer. */
    var opened by mutableFloatStateOf(if (key == null) 0f else 1f)
        private set
    var closing by mutableStateOf(false)
        private set

    /** Whether the bars show, which a tap changes. */
    var controls by mutableStateOf(controls)
    var zoom by mutableStateOf(Zoom())
        private set
    var pull by mutableStateOf(Pull())
        private set

    /** The room for the photo, and the photo's width over its height. */
    var room by mutableStateOf(Size.Zero)
    var aspect by mutableFloatStateOf(1f)
    private val frame get() = Frame(room.width, room.height, aspect)

    /** Whether it has come out of its tile. */
    val isOpen: Boolean by derivedStateOf { opened == 1f }

    val showsBars: Boolean by derivedStateOf { this.controls && opened > 0f && !closing && pull.share == 0f }

    /** At rest, when a swipe goes on to the next photo. */
    val turns: Boolean by derivedStateOf { isOpen && !closing && zoom.isFit && pull == Pull() }

    /** Only one thing moves the photo at a time, the last one that wants to. */
    private val moves = MutatorMutex()

    /**
     * Where the photo is drawn in its page. On its way or pulled it is drawn at its smallest, all of it, and the page is moved
     * and enlarged: a page draws nothing beyond its own edges.
     */
    fun place(): Rect = frame.place(if (isOpen && !closing && pull == Pull()) zoom else Zoom())

    /** How many pixels wide the photo is on the screen, with what is beyond the edges. */
    val width: Float get() = frame.fitted.width * zoom.scale

    /** Where the photo is on the screen: on its way out of its [tile] or, without one, where it goes. */
    fun box(tile: Rect?): Rect {
        val rest = pull.move(frame.place(zoom), room)
        return if (tile == null) rest else lerp(tile, rest, opened)
    }

    /** Takes the asset at [index] out of its tile. */
    suspend fun open(
        timeline: Timeline,
        index: Int,
    ) {
        key = timeline.key(index)
        takenAt = timeline.takenAt(index)
        controls = true
        zoom = Zoom()
        pull = Pull()
        opened = 0f
        moves.mutate {
            animate(0f, 1f, animationSpec = tween(OPEN_MS, easing = StandardEasing)) { value, _ -> opened = value }
        }
    }

    suspend fun close() {
        if (key == null || closing) return
        closing = true
        moves.mutate {
            val spec = tween<Float>(CLOSE_MS, easing = StandardEasing)
            animate(opened, 0f, animationSpec = spec) { value, _ -> opened = value }
        }
        key = null
        closing = false
    }

    /** Finds the asset in [timeline], or the one now in its place; null when there is none. */
    fun indexIn(timeline: Timeline): Int? = key?.let { timeline.indexNear(it, takenAt) }

    /** Shows the asset at [index]. */
    fun turnTo(
        timeline: Timeline,
        index: Int,
    ) {
        if (key == null || timeline.key(index) == key) return
        key = timeline.key(index)
        takenAt = timeline.takenAt(index)
        zoom = Zoom()
    }

    /** Stops what moves on its own, since a finger is on it. */
    suspend fun hold() = moves.mutate {}

    fun pinch(
        centre: Offset,
        distance: Offset,
        factor: Float,
    ) {
        zoom = frame.pan(frame.zoomAt(zoom, factor, centre), distance)
    }

    suspend fun toggleZoom(point: Offset) =
        moves.mutate {
            val from = frame.place(zoom)
            val target = frame.toggle(zoom, point)
            val to = frame.place(target)
            // Between two places on the screen, which is a zoom around one point; between two scales it is not.
            animate(0f, 1f, animationSpec = tween(ZOOM_MS, easing = StandardEasing)) { value, _ ->
                zoom = frame.zoomOf(lerp(from, to, value))
            }
            zoom = target
        }

    /** Lets an enlarged photo slide on at [velocity]. */
    suspend fun fling(
        velocity: Offset,
        density: Density,
    ) = moves.mutate {
        var last = Offset.Zero
        Animatable<Offset, AnimationVector2D>(last, Offset.VectorConverter)
            .animateDecay(velocity, splineBasedDecay(density)) {
                zoom = frame.pan(zoom, value - last)
                last = value
            }
    }

    fun pullTo(pull: Pull) {
        if (!closing) this.pull = pull
    }

    /** Lets the photo go back to its place. */
    suspend fun release() =
        moves.mutate {
            val from = pull
            animate(1f, 0f, animationSpec = tween(RELEASE_MS, easing = StandardEasing)) { value, _ ->
                pull = Pull(from.offset * value, from.share * value)
            }
            // An offset of -0.0 is not equal to none.
            pull = Pull()
        }

    companion object {
        private const val OPEN_MS = 380
        private const val CLOSE_MS = 340
        private const val ZOOM_MS = 240
        private const val RELEASE_MS = 240

        val Saver: Saver<ViewerState, Any> =
            listSaver(
                save = { state -> listOf(state.key.takeUnless { state.closing }, state.takenAt, state.controls) },
                restore = { (key, takenAt, controls) ->
                    ViewerState(key as Long?, takenAt as Long, controls as Boolean)
                },
            )
    }
}
