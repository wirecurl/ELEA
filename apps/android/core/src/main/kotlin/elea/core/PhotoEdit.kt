package elea.core

import kotlinx.serialization.Serializable
import kotlin.math.PI
import kotlin.math.abs
import kotlin.math.cos
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sin

/** The furthest a photo is straightened either way, in degrees. */
public const val MAX_STRAIGHTEN: Double = 45.0

/** The fewest pixels a crop keeps per side, or all of a side that is shorter. */
internal const val MIN_CROP = 64.0

/** How far a crop may reach over the edge, in parts of a side, as the size of a preview is rounded. */
private const val TOLERANCE = 0.002

/** From how much on two numbers of an edit differ. */
private const val NEAR = 1e-6

/** How much two ratios may differ by rounding a preview to whole pixels. */
private const val SAME_RATIO = 0.01

/** The size of a picture in pixels. */
public data class PhotoSize(
    val width: Int,
    val height: Int,
) {
    /** The size after so many quarter turns. */
    public fun turned(quarterTurns: Int): PhotoSize = if (quarterTurns % 2 == 0) this else PhotoSize(height, width)
}

/** Whole pixels of a picture. */
public data class PixelArea(
    val left: Int,
    val top: Int,
    val width: Int,
    val height: Int,
)

/**
 * How a photo is shown instead of its file, which never changes. What the numbers mean is defined in the protocol crate
 * (`edit.rs`), so that the server draws the same picture: the photo is shown in [perspective], mirrored left to right,
 * turned clockwise by [quarterTurns], straightened clockwise by so many degrees inside a frame that keeps its size, and
 * cut to [crop].
 */
@Serializable
public data class PhotoEdit(
    val mirrored: Boolean = false,
    /** 0 to 3, clockwise. */
    val quarterTurns: Int = 0,
    val straighten: Double = 0.0,
    /** In parts of the photo as it is turned. */
    val crop: Area = Area.WHOLE,
    val perspective: Perspective = Perspective(),
) {
    /** Whether the numbers are in their ranges and the crop fits a photo of this [size] as displayed. */
    public fun isValid(size: PhotoSize): Boolean {
        // Comparisons with NaN are false, so none gets past these.
        if (quarterTurns !in 0..3 || !(straighten >= -MAX_STRAIGHTEN && straighten <= MAX_STRAIGHTEN)) return false
        if (!perspective.isValid) return false
        if (!isWithin(crop.left, crop.width) || !isWithin(crop.top, crop.height)) return false
        val turned = size.turned(quarterTurns)
        if (!isLarge(crop.width, turned.width) || !isLarge(crop.height, turned.height)) return false
        val inside = -TOLERANCE..1 + TOLERANCE
        val source = source(size)
        return listOf(crop.left, crop.left + crop.width).all { x ->
            listOf(crop.top, crop.top + crop.height).all { y ->
                val (sourceX, sourceY) = source.point(x * turned.width, y * turned.height)
                sourceX / size.width in inside && sourceY / size.height in inside
            }
        }
    }

    /** The pixels the crop takes from a turned picture of the size [turned]. */
    public fun cropOf(turned: PhotoSize): PixelArea {
        val (left, width) = pixels(crop.left, crop.width, turned.width)
        val (top, height) = pixels(crop.top, crop.height, turned.height)
        return PixelArea(left, top, width, height)
    }

    /** The size of the picture this makes of a photo of this [size]. */
    public fun sizeOf(size: PhotoSize): PhotoSize =
        cropOf(size.turned(quarterTurns)).let { PhotoSize(it.width, it.height) }

    /** The same edit with the result turned clockwise by further quarters. */
    public fun turnedBy(quarters: Int): PhotoEdit =
        (0 until quarters.mod(4)).fold(this) { edit, _ ->
            val (left, top, width, height) = edit.crop
            edit.copy(
                quarterTurns = (edit.quarterTurns + 1) % 4,
                crop = Area(max(1 - (top + height), 0.0), left, height, width),
            )
        }

    /** By how many quarters the picture of [other] is turned clockwise to be the one of this; null if that is not all. */
    public fun turnsFrom(other: PhotoEdit): Int? = (0..3).firstOrNull { isLike(other.turnedBy(it)) }

    /** What is left to do to the picture of [other] to get the one of this; null where that shows only a part. */
    public fun after(other: PhotoEdit): PhotoEdit? {
        val isFlipped = mirrored != other.mirrored
        if (!other.isLike(PhotoEdit(other.mirrored, other.quarterTurns))) return null
        // Mirroring turns a turn around.
        val turns = if (isFlipped) quarterTurns + other.quarterTurns else quarterTurns - other.quarterTurns
        return copy(
            mirrored = isFlipped,
            quarterTurns = turns.mod(4),
            perspective = perspective.asSeen(other.mirrored, other.quarterTurns),
        )
    }

    /** Whether both draw the same picture. */
    public fun isLike(other: PhotoEdit): Boolean =
        mirrored == other.mirrored &&
            quarterTurns == other.quarterTurns &&
            abs(straighten - other.straighten) < NEAR &&
            abs(perspective.vertical - other.perspective.vertical) < NEAR &&
            abs(perspective.horizontal - other.perspective.horizontal) < NEAR &&
            abs(crop.left - other.crop.left) < NEAR &&
            abs(crop.top - other.crop.top) < NEAR &&
            abs(crop.width - other.crop.width) < NEAR &&
            abs(crop.height - other.crop.height) < NEAR

    /**
     * Where the part [area] of a photo of this [size] is in the edited one, in parts of it. Its centre is where the photo
     * shows that. A part that was straightened keeps its size and stays upright, and a perspective changes its sides as
     * it does the photo around its centre. It may lie outside, partly or whole.
     */
    public fun placeOf(
        area: Area,
        size: PhotoSize,
    ): Area {
        var (left, top, width, height) = tilted(area, size)
        if (mirrored) left = 1 - left - width
        repeat(quarterTurns) {
            val right = 1 - top - height
            top = left
            left = right
            val side = width
            width = height
            height = side
        }
        val turned = size.turned(quarterTurns)
        val (sin, cos) = turn(straighten)
        val x = (left + width / 2 - 0.5) * turned.width
        val y = (top + height / 2 - 0.5) * turned.height
        val centreX = 0.5 + (x * cos - y * sin) / turned.width
        val centreY = 0.5 + (x * sin + y * cos) / turned.height
        return Area(
            left = (centreX - width / 2 - crop.left) / crop.width,
            top = (centreY - height / 2 - crop.top) / crop.height,
            width = width / crop.width,
            height = height / crop.height,
        )
    }

    /** The part of a photo of this [size] that is at [place] in the edited one: the way back from [placeOf]. */
    public fun partAt(
        place: Area,
        size: PhotoSize,
    ): Area {
        val turned = size.turned(quarterTurns)
        var width = place.width * crop.width
        var height = place.height * crop.height
        val centreX = crop.left + place.left * crop.width + width / 2
        val centreY = crop.top + place.top * crop.height + height / 2
        val (x, y) = straightenedFrom(centreX * turned.width, centreY * turned.height, turned)
        var left = x / turned.width - width / 2
        var top = y / turned.height - height / 2
        repeat(quarterTurns) {
            val down = 1 - left - width
            left = top
            top = down
            val side = width
            width = height
            height = side
        }
        if (mirrored) left = 1 - left - width
        return tiltedBack(Area(left, top, width, height), size)
    }

    /** A part of a photo of this [size] once the perspective moved it. */
    private fun tilted(
        area: Area,
        size: PhotoSize,
    ): Area {
        if (perspective.isNeutral) return area
        val (x, y) = (area.left + area.width / 2) * size.width to (area.top + area.height / 2) * size.height
        val there = perspective.projection(size)
        val (across, down) = there.growth(x, y)
        val (movedX, movedY) = there.point(x, y)
        return area.around(movedX / size.width, movedY / size.height, across, down)
    }

    /** The way back from [tilted]. */
    private fun tiltedBack(
        area: Area,
        size: PhotoSize,
    ): Area {
        if (perspective.isNeutral) return area
        val (x, y) = (area.left + area.width / 2) * size.width to (area.top + area.height / 2) * size.height
        val (beforeX, beforeY) = perspective.wayBack(size).point(x, y)
        val (across, down) = perspective.projection(size).growth(beforeX, beforeY)
        return area.around(beforeX / size.width, beforeY / size.height, 1 / across, 1 / down)
    }

    /** From the pixels of a photo of this [size] to those of the frame its crop is measured in. */
    public fun projection(size: PhotoSize): Projection {
        val (sin, cos) = turn(straighten + 90 * quarterTurns)
        val flip = if (mirrored) -1 else 1
        val turned = size.turned(quarterTurns)
        val flat =
            Projection
                .shift(-size.width / 2.0, -size.height / 2.0)
                .then(Projection.affine(doubleArrayOf(cos * flip, -sin, 0.0), doubleArrayOf(sin * flip, cos, 0.0)))
                .then(Projection.shift(turned.width / 2.0, turned.height / 2.0))
        return if (perspective.isNeutral) flat else perspective.projection(size).then(flat)
    }

    /** The way back from [projection]: what each point of the frame shows. */
    public fun source(size: PhotoSize): Projection {
        val (sin, cos) = turn(straighten + 90 * quarterTurns)
        val flip = if (mirrored) -1 else 1
        val turned = size.turned(quarterTurns)
        val flat =
            Projection
                .shift(-turned.width / 2.0, -turned.height / 2.0)
                .then(Projection.affine(doubleArrayOf(cos * flip, sin * flip, 0.0), doubleArrayOf(-sin, cos, 0.0)))
                .then(Projection.shift(size.width / 2.0, size.height / 2.0))
        return if (perspective.isNeutral) flat else flat.then(perspective.wayBack(size))
    }

    /** How much larger than in a photo of this [size] the middle of a part [area] of it shows, once in perspective. */
    public fun enlargementAt(
        area: Area,
        size: PhotoSize,
    ): Double {
        if (perspective.isNeutral) return 1.0
        val (x, y) = area.left + area.width / 2 to area.top + area.height / 2
        return perspective.projection(size).enlargement(x * size.width, y * size.height)
    }

    /**
     * How much larger than in a photo of this [size] the part shows that the perspective enlarges the most of what is
     * left of it.
     */
    public fun mostEnlarged(size: PhotoSize): Double {
        if (perspective.isNeutral) return 1.0
        val source = source(size)
        val turned = size.turned(quarterTurns)
        return listOf(crop.left, crop.left + crop.width).maxOf { x ->
            listOf(crop.top, crop.top + crop.height).maxOf { y ->
                1 / source.enlargement(x * turned.width, y * turned.height)
            }
        }
    }

    /** The point of the turned picture that the point [x], [y] shows once it is straightened. */
    private fun straightenedFrom(
        x: Double,
        y: Double,
        turned: PhotoSize,
    ): Pair<Double, Double> {
        val (sin, cos) = turn(straighten)
        val (across, down) = x - turned.width / 2.0 to y - turned.height / 2.0
        return turned.width / 2.0 + across * cos + down * sin to turned.height / 2.0 - across * sin + down * cos
    }

    public companion object {
        /** Shows the file as it is. */
        public val NONE: PhotoEdit = PhotoEdit()
    }
}

/** This part with its middle at [x], [y] and its sides so much longer. */
private fun Area.around(
    x: Double,
    y: Double,
    across: Double,
    down: Double,
) = Area(x - width * across / 2, y - height * down / 2, width * across, height * down)

/** The sine and cosine of so many [degrees]. */
internal fun turn(degrees: Double): Pair<Double, Double> = (degrees * PI / 180).let { sin(it) to cos(it) }

private fun isWithin(
    start: Double,
    length: Double,
) = start >= 0 && length > 0 && start + length <= 1 + Math.ulp(1.0)

private fun isLarge(
    part: Double,
    side: Int,
) = part * side >= min(MIN_CROP, side.toDouble()) - 0.5

/** The first pixel and the number of pixels that a part of a side of [side] pixels takes; halves round up. */
private fun pixels(
    start: Double,
    length: Double,
    side: Int,
): Pair<Int, Int> {
    fun whole(value: Double) = floor(value * side + 0.5).coerceIn(0.0, side.toDouble()).toInt()
    val pixels = max(whole(length), 1)
    return min(whole(start), max(side - pixels, 0)) to pixels
}

/**
 * The size of the photo an edit starts from, which looks as large as [seen]. Its [file] says it exactly, unless what the
 * server shows of that, as of some RAWs, is of another shape; then only the picture tells.
 */
public fun photoSizeOf(
    file: PhotoSize?,
    seen: PhotoSize,
): PhotoSize {
    if (file == null || file.width <= 0 || file.height <= 0) return seen
    val ratio = seen.width.toDouble() / seen.height

    fun isLikeSeen(size: PhotoSize) = abs(size.width.toDouble() / size.height / ratio - 1) < SAME_RATIO
    return listOf(file, file.turned(1)).firstOrNull(::isLikeSeen) ?: seen
}
