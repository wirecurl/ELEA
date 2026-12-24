package elea.android.ui.places

import androidx.compose.ui.geometry.Offset
import elea.store.Coordinates
import elea.store.PlaceSummary
import elea.store.Tile
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.asinh
import kotlin.math.atan
import kotlin.math.floor
import kotlin.math.hypot
import kotlin.math.log2
import kotlin.math.max
import kotlin.math.min
import kotlin.math.pow
import kotlin.math.round
import kotlin.math.roundToInt
import kotlin.math.sinh
import kotlin.math.tan

/** The side of a tile at its own zoom level, in dp. */
private const val TILE = 256

/** Beyond this latitude a square map of the world ends. */
private const val MERCATOR_LIMIT = 85.05112878

/** A single place is shown about as wide as a city. */
internal const val FITTED_ZOOM = 12.0

/** From this share of the way to the next zoom level on, its tiles are shown, so that names keep about their size. */
private const val NEXT_TILES = 0.5

/** A point on the square map of the world, from 0 to 1 eastwards from the date line and southwards from the top. */
internal data class WorldPoint(
    val x: Double,
    val y: Double,
)

/** Where a place is on the map, in the projection the tiles are drawn in. */
internal fun worldPoint(
    latitude: Double,
    longitude: Double,
): WorldPoint {
    val radians = latitude.coerceIn(-MERCATOR_LIMIT, MERCATOR_LIMIT) * PI / 180
    return WorldPoint((longitude + 180) / 360, (1 - asinh(tan(radians)) / PI) / 2)
}

/** What is at a point of the map, to about a decimetre. */
internal fun WorldPoint.coordinates(): Coordinates {
    fun rounded(degrees: Double) = round(degrees * 1e6) / 1e6
    val latitude = atan(sinh(PI * (1 - 2 * y))) * 180 / PI
    return Coordinates(rounded(latitude), rounded(wrapped(x) * 360 - 180))
}

internal val PlaceSummary.point: WorldPoint get() = worldPoint(latitude, longitude)

/** What the map shows: the point in its middle, and the zoom level, at which the world is 2 to its power tiles wide. */
internal data class MapView(
    val centre: WorldPoint,
    val zoom: Double,
)

/** A tile and the pixels on the screen that it fills. */
internal data class PlacedTile(
    val tile: Tile,
    val left: Int,
    val top: Int,
    val right: Int,
    val bottom: Int,
)

/** The world is round: whatever leaves it in the east comes back in the west. */
private fun wrapped(x: Double): Double = x - floor(x)

/** How far it is from [from] to [to] the short way round, eastwards above zero. */
private fun across(
    from: Double,
    to: Double,
): Double = wrapped(to - from + 0.5) - 0.5

/** The arithmetic of a map that is [width] times [height] pixels large, of which [density] make a dp. */
internal data class MapFrame(
    val width: Int,
    val height: Int,
    val density: Float,
) {
    /** The width of the world in pixels. */
    fun world(zoom: Double): Double = TILE * density * 2.0.pow(zoom)

    /** The level at which the world is as wide as the map, so that every place shows once. */
    val minZoom: Double get() = log2(width / (TILE * density).toDouble()).coerceIn(0.0, MAX_ZOOM)

    /** Keeps the map from leaving the world to the north or south. */
    fun clamped(view: MapView): MapView {
        val zoom = view.zoom.coerceIn(minZoom, MAX_ZOOM)
        val half = height / 2 / world(zoom)
        val y = if (half >= 0.5) 0.5 else view.centre.y.coerceIn(half, 1 - half)
        return MapView(WorldPoint(wrapped(view.centre.x), y), zoom)
    }

    /** Where a point is on the screen, or would be. */
    fun place(
        view: MapView,
        point: WorldPoint,
    ): Offset {
        val world = world(view.zoom)
        return Offset(
            (width / 2.0 + across(view.centre.x, point.x) * world).toFloat(),
            (height / 2.0 + (point.y - view.centre.y) * world).toFloat(),
        )
    }

    /** What is at the [point] of the screen; beyond the edge of the world what is there. */
    fun pointAt(
        view: MapView,
        point: Offset,
    ): WorldPoint {
        val world = world(view.zoom)
        return WorldPoint(
            wrapped(view.centre.x + (point.x - width / 2.0) / world),
            (view.centre.y + (point.y - height / 2.0) / world).coerceIn(0.0, 1.0),
        )
    }

    /** Moves the map by [distance] pixels, as a finger does. */
    fun pan(
        view: MapView,
        distance: Offset,
    ): MapView {
        val world = world(view.zoom)
        val centre = WorldPoint(view.centre.x - distance.x / world, view.centre.y - distance.y / world)
        return clamped(view.copy(centre = centre))
    }

    /** Changes the zoom level; what is at [point] stays there. */
    fun zoomTo(
        view: MapView,
        zoom: Double,
        point: Offset = Offset(width / 2f, height / 2f),
    ): MapView {
        val target = zoom.coerceIn(minZoom, MAX_ZOOM)
        val reach = 1 / world(view.zoom) - 1 / world(target)
        val centre =
            WorldPoint(
                view.centre.x + (point.x - width / 2.0) * reach,
                view.centre.y + (point.y - height / 2.0) * reach,
            )
        return clamped(MapView(centre, target))
    }

    /** The view that shows all [points] with [padding] pixels around them; the whole world without any. */
    fun fit(
        points: List<WorldPoint>,
        padding: Float,
        maxZoom: Double = FITTED_ZOOM,
    ): MapView {
        if (points.isEmpty()) return clamped(MapView(WorldPoint(0.5, 0.5), 0.0))
        // Around the world, the widest gap between two neighbours is what need not be shown.
        val xs = points.map { wrapped(it.x) }.sorted()
        val gaps = xs.indices.map { if (it == 0) xs.first() + 1 - xs.last() else xs[it] - xs[it - 1] }
        val first = gaps.indices.maxBy { gaps[it] }
        val wide = 1 - gaps[first]
        val top = points.minOf { it.y }
        val high = points.maxOf { it.y } - top

        fun zoomFor(
            room: Float,
            share: Double,
        ) = if (share <= 0) MAX_ZOOM else log2(max(1f, room) / share / (TILE * density))

        val zoom = min(zoomFor(width - 2 * padding, wide), zoomFor(height - 2 * padding, high)).coerceAtMost(maxZoom)
        return clamped(MapView(WorldPoint(xs[first] + wide / 2, top + high / 2), zoom))
    }

    /** The view at [share] of the way between two, along which one point of the map stays in its place. */
    fun between(
        from: MapView,
        to: MapView,
        share: Double,
    ): MapView {
        val zoom = from.zoom + (to.zoom - from.zoom) * share
        val (start, end, now) = listOf(from.zoom, to.zoom, zoom).map { 1 / world(it) }
        val left = if (abs(start - end) < end * 1e-6) 1 - share else (now - end) / (start - end)
        val x = to.centre.x + across(to.centre.x, from.centre.x) * left
        return clamped(MapView(WorldPoint(x, to.centre.y + (from.centre.y - to.centre.y) * left), zoom))
    }

    /** The tiles that cover the screen, those in the middle first. Their edges are whole pixels and meet. */
    fun tiles(view: MapView): List<PlacedTile> {
        if (width <= 0 || height <= 0) return emptyList()
        val level = floor(view.zoom + 1 - NEXT_TILES).toInt().coerceIn(0, Tile.MAX_ZOOM)
        val count = 1 shl level
        val side = world(view.zoom) / count
        val left = view.centre.x * count - width / 2 / side
        val top = view.centre.y * count - height / 2 / side

        fun edge(
            index: Int,
            start: Double,
        ) = ((index - start) * side).roundToInt()

        val columns = floor(left).toInt()..floor(left + width / side).toInt()
        val rows = max(0, floor(top).toInt())..min(count - 1, floor(top + height / side).toInt())
        val middle = (left + width / 2 / side - 0.5) to (top + height / 2 / side - 0.5)
        return rows
            .flatMap { y -> columns.map { x -> x to y } }
            .sortedBy { (x, y) -> hypot(x - middle.first, y - middle.second) }
            .map { (x, y) ->
                val tile = Tile(level, Math.floorMod(x, count), y)
                PlacedTile(tile, edge(x, left), edge(y, top), edge(x + 1, left), edge(y + 1, top))
            }.filter { it.right > 0 && it.bottom > 0 && it.left < width && it.top < height }
    }

    companion object {
        const val MAX_ZOOM: Double = Tile.MAX_ZOOM.toDouble()
    }
}

/** Places close enough on the map to share a marker. */
internal class Cluster(
    /** The most photographed first; it gives the marker its position and cover. */
    val places: List<PlaceSummary>,
) {
    val lead: PlaceSummary get() = places.first()
    val point: WorldPoint = lead.point
    val count: Int get() = places.sumOf { it.count }

    /** Stays the same while the marker stands for the same places. */
    val key: String get() = "${lead.id}:${places.size}"
}

/**
 * Groups the places whose markers would overlap at the zoom [level], [spacing] dp apart, as the web app does: each
 * place joins the first group whose leading place is that close, the most photographed places leading.
 */
internal fun clusterPlaces(
    places: List<PlaceSummary>,
    level: Int,
    spacing: Float,
): List<Cluster> {
    val reach = spacing / (TILE * 2.0.pow(level))
    val clusters = ArrayList<Pair<WorldPoint, MutableList<PlaceSummary>>>()
    for (place in places.sortedByDescending { it.count }) {
        val point = place.point
        val near =
            clusters.firstOrNull { (lead) -> hypot(across(lead.x, point.x), lead.y - point.y) < reach }
        if (near != null) near.second += place else clusters += point to mutableListOf(place)
    }
    return clusters.map { Cluster(it.second) }
}
