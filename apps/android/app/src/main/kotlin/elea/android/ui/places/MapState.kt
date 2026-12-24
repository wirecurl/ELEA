package elea.android.ui.places

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationSpec
import androidx.compose.animation.core.AnimationVector2D
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.splineBasedDecay
import androidx.compose.foundation.MutatorMutex
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.Density
import elea.android.ui.theme.Motion
import elea.store.PlaceSummary
import kotlin.math.floor
import kotlin.math.log2
import kotlin.math.max
import kotlin.math.round

/** How far apart the markers of two places must be, in dp, not to be shown as one. */
private const val SPACING = 64f

/** Room around the places a view is made for, in dp. */
private const val PADDING = 56f

/** Where the user moved the map to; until they do, it shows the [start] or all places. */
@Stable
internal class MapState(
    moved: MapView? = null,
) {
    private var moved: MapView? by mutableStateOf(moved)

    /** Its room, which it knows once it is laid out. */
    var frame by mutableStateOf(MapFrame(0, 0, 1f))
    var places: List<PlaceSummary> by mutableStateOf(emptyList())
    var start: WorldPoint? by mutableStateOf(null)

    private val fitted by derivedStateOf {
        frame.fit(start?.let(::listOf) ?: places.map { it.point }, PADDING * frame.density)
    }

    /** Whether the user moved it, by whatever means. */
    val isMoved: Boolean by derivedStateOf { this.moved != null }

    val view: MapView get() = moved?.let(frame::clamped) ?: fitted

    private val level by derivedStateOf { floor(view.zoom).toInt() }
    val clusters: List<Cluster> by derivedStateOf { clusterPlaces(places, level, SPACING) }

    val canZoomIn: Boolean by derivedStateOf { view.zoom < MapFrame.MAX_ZOOM }
    val canZoomOut: Boolean by derivedStateOf { view.zoom > frame.minZoom }

    /** Only one thing moves the map at a time, the last one that wants to. */
    private val moves = MutatorMutex()

    /** Stops what moves on its own, since a finger is on it. */
    suspend fun hold() = moves.mutate {}

    fun pan(distance: Offset) {
        moved = frame.pan(view, distance)
    }

    /** Enlarges the map by [factor] around [point], which itself moves by [distance]. */
    fun pinch(
        point: Offset,
        distance: Offset,
        factor: Float,
    ) {
        val zoom = view.zoom + log2(factor.toDouble())
        moved = frame.pan(frame.zoomTo(view, zoom, point), distance)
    }

    /** Lets the map slide on at [velocity]. */
    suspend fun fling(
        velocity: Offset,
        density: Density,
    ) = moves.mutate {
        var last = Offset.Zero
        Animatable<Offset, AnimationVector2D>(last, Offset.VectorConverter)
            .animateDecay(velocity, splineBasedDecay(density)) {
                pan(value - last)
                last = value
            }
    }

    /** Goes [steps] whole zoom levels closer, around [point] or the middle. */
    suspend fun zoomBy(
        steps: Int,
        point: Offset = Offset(frame.width / 2f, frame.height / 2f),
    ) = moveTo(frame.zoomTo(view, round(view.zoom) + steps, point), Motion.control())

    /**
     * Goes closer to the places of a marker, as far as it takes to part them. False when that does not go any further,
     * since they lie at one spot.
     */
    suspend fun part(cluster: Cluster): Boolean {
        if (cluster.places.size == 1 || view.zoom >= MapFrame.MAX_ZOOM - 1) return false
        val whole = frame.fit(cluster.places.map { it.point }, 2 * PADDING * frame.density, MapFrame.MAX_ZOOM)
        moveTo(whole.copy(zoom = max(whole.zoom, view.zoom + 1)), Motion.page())
        return true
    }

    /** Goes to where [point] is in the middle, as close as a city is shown. */
    suspend fun goTo(point: WorldPoint) = moveTo(frame.clamped(MapView(point, FITTED_ZOOM)), Motion.page())

    private suspend fun moveTo(
        target: MapView,
        spec: AnimationSpec<Float>,
    ) = moves.mutate {
        val from = view
        animate(0f, 1f, animationSpec = spec) { share, _ -> moved = frame.between(from, target, share.toDouble()) }
    }

    companion object {
        val Saver: Saver<MapState, Any> =
            listSaver(
                // A map that was not moved saves nothing.
                save = { state -> state.moved?.run { listOf(centre.x, centre.y, zoom) }.orEmpty() },
                restore = { (x, y, zoom) -> MapState(MapView(WorldPoint(x, y), zoom)) },
            )
    }
}
