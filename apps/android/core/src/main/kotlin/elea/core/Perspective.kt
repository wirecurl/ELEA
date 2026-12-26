package elea.core

import kotlinx.serialization.Serializable
import kotlin.math.abs
import kotlin.math.hypot
import kotlin.math.sqrt

/** The furthest either number of a [Perspective] goes. */
public const val MAX_TILT: Double = 100.0

/** The tilt of the camera that stands for, as its tangent: 30 degrees. */
private const val STEEPEST = 0.5773502691896258

/** How far the camera is taken to be from the picture, in halves of its diagonal. */
private const val DISTANCE = 1.2

/** The least a coordinate is divided by. What is that far outside the photo was beside the camera or behind it. */
private const val HORIZON = 1e-3

/** The two numbers of a [Perspective]. */
public enum class Tilt { VERTICAL, HORIZONTAL }

/**
 * By how much a photo is shown as if the camera had not been tilted, which straightens lines that lean. The formula is in
 * the protocol crate (`perspective.rs`).
 */
@Serializable
public data class Perspective(
    /** Above 0 the lower part gets smaller and the upper one larger: for a camera that looked up. -100 to 100. */
    val vertical: Double = 0.0,
    /** Above 0 the right part gets smaller and the left one larger. -100 to 100. */
    val horizontal: Double = 0.0,
) {
    /** Whether it changes nothing. */
    public val isNeutral: Boolean get() = vertical == 0.0 && horizontal == 0.0

    internal val isValid: Boolean get() = listOf(vertical, horizontal).all { it >= -MAX_TILT && it <= MAX_TILT }

    public operator fun get(way: Tilt): Double = if (way == Tilt.VERTICAL) vertical else horizontal

    internal fun with(
        way: Tilt,
        amount: Double,
    ) = if (way == Tilt.VERTICAL) copy(vertical = amount) else copy(horizontal = amount)

    /** That of a file as the photo has it once it is mirrored and turned. */
    public fun asSeen(
        mirrored: Boolean,
        quarterTurns: Int,
    ): Perspective {
        // The two numbers are an arrow to where the photo gets smaller, which turns along with it. There is a -0.0.
        val flipped = if (mirrored) copy(horizontal = 0 - horizontal) else this
        return (0 until quarterTurns).fold(flipped) { arrow, _ -> Perspective(arrow.horizontal, 0 - arrow.vertical) }
    }

    /** That of a file which the photo has as this once it is mirrored and turned: the way back from [asSeen]. */
    internal fun ofFile(
        mirrored: Boolean,
        quarterTurns: Int,
    ): Perspective {
        val turned = asSeen(false, (4 - quarterTurns) % 4)
        return if (mirrored) turned.copy(horizontal = 0 - turned.horizontal) else turned
    }

    /** From the pixels of a photo of this [size] to where they show, in pixels of a frame as large. */
    internal fun projection(size: PhotoSize): Projection = along(size, 1)

    /** The way back from [projection]. */
    internal fun wayBack(size: PhotoSize): Projection = along(size, -1)

    /** A turn of the camera and the one the other way round are the inverse of each other, but for the scale. */
    private fun along(
        size: PhotoSize,
        direction: Int,
    ): Projection {
        val (h, v) = horizontal / MAX_TILT * STEEPEST to vertical / MAX_TILT * STEEPEST
        val slope = sqrt(1 + h * h + v * v)
        val fade = direction * 2 / (DISTANCE * hypot(size.width.toDouble(), size.height.toDouble()))
        val part = direction / (1 + slope)
        val own = if (direction < 0) slope else 1.0
        return Projection
            .shift(-size.width / 2.0, -size.height / 2.0)
            .then(
                Projection(
                    doubleArrayOf(own + h * h * part, h * v * part, 0.0),
                    doubleArrayOf(h * v * part, own + v * v * part, 0.0),
                    doubleArrayOf(h * fade, v * fade, own),
                ),
            ).then(Projection.shift(size.width / 2.0, size.height / 2.0))
    }
}

/**
 * A map of a plane that keeps straight lines straight, as the rows of the matrix that `(x, y, 1)` is multiplied by; the
 * result is divided by its last number.
 */
public class Projection internal constructor(
    private vararg val rows: DoubleArray,
) {
    /** The nine numbers, row by row. */
    public val numbers: List<Double> get() = rows.flatMap { it.asList() }

    /** First this, then [next]. */
    internal fun then(next: Projection) =
        Projection(
            *Array(3) { row ->
                DoubleArray(3) { column -> (0..2).sumOf { next.rows[row][it] * rows[it][column] } }
            },
        )

    /** Where the point [x], [y] goes. */
    public fun point(
        x: Double,
        y: Double,
    ): Pair<Double, Double> {
        val depth = at(2, x, y).coerceAtLeast(HORIZON)
        return at(0, x, y) / depth to at(1, x, y) / depth
    }

    /** How much larger what is at the point [x], [y] gets along the rows and along the columns. */
    internal fun growth(
        x: Double,
        y: Double,
    ): Pair<Double, Double> {
        val (across, down) = point(x, y)
        val depth = at(2, x, y).coerceAtLeast(HORIZON)
        return (rows[0][0] - across * rows[2][0]) / depth to (rows[1][1] - down * rows[2][1]) / depth
    }

    /** How much larger what is at the point [x], [y] gets, as a side of a square of the same area. */
    public fun enlargement(
        x: Double,
        y: Double,
    ): Double {
        val (across, down) = point(x, y)
        val depth = at(2, x, y).coerceAtLeast(HORIZON)

        fun slope(
            row: Int,
            column: Int,
        ) = (rows[row][column] - (if (row == 0) across else down) * rows[2][column]) / depth
        // Mirrored, it is below 0.
        return sqrt(abs(slope(0, 0) * slope(1, 1) - slope(0, 1) * slope(1, 0)))
    }

    private fun at(
        row: Int,
        x: Double,
        y: Double,
    ) = rows[row][0] * x + rows[row][1] * y + rows[row][2]

    internal companion object {
        /** Takes `(x, y)` to `(a x + b y + left, c x + d y + top)`. */
        fun affine(
            across: DoubleArray,
            down: DoubleArray,
        ) = Projection(across, down, doubleArrayOf(0.0, 0.0, 1.0))

        fun shift(
            x: Double,
            y: Double,
        ) = affine(doubleArrayOf(1.0, 0.0, x), doubleArrayOf(0.0, 1.0, y))
    }
}
