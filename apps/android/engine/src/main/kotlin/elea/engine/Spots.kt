package elea.engine

import elea.core.Place
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import kotlinx.serialization.Serializable

/** How large spots can be, each step the same part larger than the one before, and how large the first one is. */
public val SPOT_SIZES: ClosedFloatingPointRange<Double> = 1.0..100.0
public const val NEW_SPOT_SIZE: Double = 45.0

/** From which [misfit][Found.misfit] on a person should look at what a patch does, as in `crates/retouch`. */
public const val POOR: Double = 8.0 / 255

/** The radius of spots of this [size], in parts of the longer side of the photo. */
public fun spotRadiusOf(size: Double): Double = Native.spotRadius(size)

public val RetouchSpot.size: Double get() = Native.spotSize(radius)

/** All of its stroke. */
public val RetouchSpot.stroke: List<Place>
    // Each piece begins where the one before ends.
    get() = pieces.flatMapIndexed { index, piece -> if (index == 0) piece.points else piece.points.drop(1) }

/** What its pieces show. */
public val RetouchSpot.sources: List<List<Place>>
    get() = pieces.map { (points, from) -> points.map { it + from } }

/** The lines around a stroke along these places. */
public fun List<Place>.outline(radius: Double): List<List<Place>> =
    FORMAT.decodeFromString(Native.strokeOutline(numbers, radius))

/** Where a spot is marked, and the middle of what it shows there. */
public data class SpotMark(
    val place: Place,
    val source: Place,
)

/** Where each of these spots is marked in what an edit of this [geometry] leaves of its photo; null where none of it is. */
public fun List<RetouchSpot>.marks(
    geometry: String,
    width: Int,
    height: Int,
): List<SpotMark?> {
    val places = Native.spotMarks(FORMAT.encodeToString(this), geometry, width, height).places
    return places.chunked(2) { (place, from) -> if (place.x.isNaN()) null else SpotMark(place, place + from) }
}

/** Whether a photo of this size may have all of these. */
public fun List<RetouchSpot>.areValid(
    width: Int,
    height: Int,
): Boolean = Native.areSpots(FORMAT.encodeToString(this), width, height)

/**
 * The stroke along the [path] of a finger that is to become a spot beside [spots] and [strokes] that wait for that; null
 * when the photo takes no more.
 */
public fun spotStroke(
    path: List<Place>,
    radius: Double,
    spots: List<RetouchSpot>,
    strokes: List<List<Place>>,
    width: Int,
    height: Int,
): List<Place>? {
    val counts = strokes.map { it.size }.toIntArray()
    return Native
        .spotStroke(path.numbers, radius, FORMAT.encodeToString(spots), counts, width, height)
        .places
        .ifEmpty { null }
}

/** This stroke [by] so much further on, as far as it stays in the photo. */
public fun List<Place>.movedBy(
    by: Place,
    width: Int,
    height: Int,
): List<Place> = Native.movedStroke(numbers, by.x, by.y, width, height).places

/** Showing what is [by] so much further on, as far as that stays in the photo; null when it would come too close. */
public fun RetouchSpot.withSourceMoved(
    by: Place,
    width: Int,
    height: Int,
): RetouchSpot? =
    Native.withSourceMoved(FORMAT.encodeToString(this), by.x, by.y, width, height)?.let { FORMAT.decodeFromString(it) }

/** What a stroke is to show, and how badly that fits. */
@Serializable
public data class Found(
    val pieces: List<RetouchPiece>,
    val misfit: Double,
)

/** Looks for patches in the RGBA [pixels] of a picture, which shows all of a photo of the full size. */
public class Finder(
    pixels: ByteArray,
    width: Int,
    height: Int,
    fullWidth: Int,
    fullHeight: Int,
) : AutoCloseable {
    private val number = Native.finder(pixels, width, height, fullWidth, fullHeight)

    /** What a stroke through these [points] can show beside [others]; null when there is no room for it. Takes a while. */
    public fun find(
        points: List<Place>,
        radius: Double,
        others: List<RetouchSpot>,
    ): Found? =
        Native.findPatches(number, points.numbers, radius, FORMAT.encodeToString(others))?.let {
            FORMAT.decodeFromString(it)
        }

    /** The same for a [spot] as it is; null when it shows what it or one of the [others] hides. */
    public fun look(
        spot: RetouchSpot,
        others: List<RetouchSpot>,
    ): Found? {
        val misfit = Native.misfit(number, FORMAT.encodeToString(spot), FORMAT.encodeToString(others))
        return if (misfit.isNaN()) null else Found(spot.pieces, misfit)
    }

    override fun close(): Unit = Native.closeFinder(number)
}

private operator fun Place.plus(other: Place) = Place(x + other.x, y + other.y)
