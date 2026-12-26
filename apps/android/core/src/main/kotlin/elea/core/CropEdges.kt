package elea.core

import kotlin.math.abs
import kotlin.math.hypot

/** How often the span is halved in which the largest crop is looked for, until that is far below a pixel. */
private const val HALVINGS = 40

/** The points `x`, `y` of a frame with `across x + down y <= most`, where [across] and [down] are a vector of length 1. */
internal class Edge(
    val across: Double,
    val down: Double,
    val most: Double,
) {
    fun beyond(
        x: Double,
        y: Double,
    ): Double = across * x + down * y - most

    /** How far the corner of a crop that is the furthest out reaches over it. */
    fun excess(box: CropBox): Double =
        beyond(
            if (across > 0) box.left + box.width else box.left,
            if (down > 0) box.top + box.height else box.top,
        )

    /** The edge that the middle of a crop has to stay within for all of it to be within this one. */
    fun around(
        width: Double,
        height: Double,
    ): Edge = Edge(across, down, most - (abs(across) * width + abs(down) * height) / 2)
}

/** The edges of the frame and of the photo as the perspective of [lying] shows it in there. */
internal fun edgesOf(
    lying: PhotoEdit,
    size: PhotoSize,
): List<Edge> {
    val there = lying.projection(size)
    val (width, height) = size.width.toDouble() to size.height.toDouble()
    val corners = listOf(0.0 to 0.0, width to 0.0, width to height, 0.0 to height).map { (x, y) -> there.point(x, y) }
    val frame = size.turned(lying.quarterTurns)
    // Mirrored, the corners go the other way round.
    val outwards = if (lying.mirrored) -1 else 1
    val sides =
        corners.zip(corners.drop(1) + corners.first()) { from, to ->
            val (x, y) = to.first - from.first to to.second - from.second
            val across = y * outwards / hypot(x, y)
            val down = -x * outwards / hypot(x, y)
            Edge(across, down, across * from.first + down * from.second)
        }
    return sides +
        listOf(
            Edge(-1.0, 0.0, 0.0),
            Edge(0.0, -1.0, 0.0),
            Edge(1.0, 0.0, frame.width.toDouble()),
            Edge(0.0, 1.0, frame.height.toDouble()),
        )
}

/**
 * The largest crop of the shape of [box] within [edges] that is no larger, at the place closest to it. A perspective
 * leaves a photo that is no longer the same on all sides of its centre, so growing it from there would end too early.
 */
internal fun fitWithin(
    box: CropBox,
    edges: List<Edge>,
): CropBox {
    fun middleOf(scale: Double) =
        closest(box.centreX, box.centreY, edges.map { it.around(scale * box.width, scale * box.height) })
    middleOf(1.0)?.let { (x, y) -> return around(x, y, box.width, box.height) }
    var (scale, tooLarge) = 0.0 to 1.0
    var middle = box.centreX to box.centreY
    repeat(HALVINGS) {
        val between = (scale + tooLarge) / 2
        val found = middleOf(between)
        if (found == null) {
            tooLarge = between
        } else {
            scale = between
            middle = found
        }
    }
    return around(middle.first, middle.second, box.width * scale, box.height * scale)
}

/** The point within [edges] that is closest to another, if there is any. */
private fun closest(
    toX: Double,
    toY: Double,
    edges: List<Edge>,
): Pair<Double, Double>? {
    val onEdges =
        edges.map { edge ->
            val beyond = edge.beyond(toX, toY)
            toX - edge.across * beyond to toY - edge.down * beyond
        }
    val crossings =
        edges.flatMapIndexed { index, one ->
            edges.drop(index + 1).map { other ->
                val determinant = one.across * other.down - other.across * one.down
                (one.most * other.down - other.most * one.down) / determinant to
                    (one.across * other.most - other.across * one.most) / determinant
            }
        }
    // Parallel edges cross nowhere, and what is no number is not within any.
    return (listOf(toX to toY) + onEdges + crossings)
        .filter { (x, y) -> edges.all { it.beyond(x, y) <= HAIR } }
        .minByOrNull { (x, y) -> hypot(x - toX, y - toY) }
}
