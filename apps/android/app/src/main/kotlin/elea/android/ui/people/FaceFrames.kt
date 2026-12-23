package elea.android.ui.people

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import elea.core.Area
import elea.store.LEAST_FACE_SIDE
import kotlin.math.abs

/** What of a frame a finger holds: all of it, or the corner at the [end] or start and at the [foot] or top. */
internal sealed interface Grip {
    data object Whole : Grip

    data class Corner(
        val end: Boolean,
        val foot: Boolean,
    ) : Grip
}

private val Corners = listOf(false, true).flatMap { foot -> listOf(false, true).map { Grip.Corner(it, foot) } }

internal fun Rect.at(corner: Grip.Corner) = Offset(if (corner.end) right else left, if (corner.foot) bottom else top)

/** What a finger at [point] takes hold of, a corner from [reach] away; null beside the [frame]. */
internal fun gripAt(
    point: Offset,
    frame: Rect,
    reach: Float,
): Grip? {
    val corner = Corners.minBy { (frame.at(it) - point).getDistance() }
    val away = (frame.at(corner) - point).getDistance()
    val inside = frame.contains(point)
    // Even a frame as small as a finger can be moved by its middle.
    val isNear = away <= reach && (!inside || away < (frame.center - point).getDistance())
    return if (isNear) corner else Grip.Whole.takeIf { inside }
}

/**
 * Puts frames around faces in a photo shown at [photo] on the screen: they stay within it, and no side gets shorter than
 * [least] pixels, so that the corners can be told apart. A frame a tap puts down is as large as [tapped].
 */
internal class FaceFrames(
    private val photo: Rect,
    private val least: Float,
    private val tapped: Size,
) {
    private val leastWidth = shortest(photo.width)
    private val leastHeight = shortest(photo.height)

    private fun shortest(shown: Float) = maxOf(LEAST_FACE_SIDE, least.toDouble() / shown).coerceAtMost(1.0)

    private fun fit(area: Area): Area {
        val width = area.width.coerceIn(leastWidth, 1.0)
        val height = area.height.coerceIn(leastHeight, 1.0)
        return Area(area.left.coerceIn(0.0, 1 - width), area.top.coerceIn(0.0, 1 - height), width, height)
    }

    private fun across(x: Float) = ((x - photo.left) / photo.width).toDouble().coerceIn(0.0, 1.0)

    private fun down(y: Float) = ((y - photo.top) / photo.height).toDouble().coerceIn(0.0, 1.0)

    /** A frame around the face at [point], as large on the screen as a head usually is, or smaller on a small photo. */
    fun around(point: Offset): Area {
        val scale = minOf(1f, photo.width / 3 / tapped.width, photo.height / 3 / tapped.height)
        val width = (tapped.width * scale / photo.width).toDouble()
        val height = (tapped.height * scale / photo.height).toDouble()
        return fit(Area(across(point.x) - width / 2, down(point.y) - height / 2, width, height))
    }

    /** The frame drawn from one point to another. */
    fun between(
        from: Offset,
        to: Offset,
    ): Area {
        val (left, right) = across(from.x) to across(to.x)
        val (top, bottom) = down(from.y) to down(to.y)
        return fit(Area(minOf(left, right), minOf(top, bottom), abs(left - right), abs(top - bottom)))
    }

    /** The [area] with what a finger holds of it moved by [distance]; the corner across from one that moves stays. */
    fun dragged(
        area: Area,
        grip: Grip,
        distance: Offset,
    ): Area {
        val x = distance.x.toDouble() / photo.width
        val y = distance.y.toDouble() / photo.height
        if (grip !is Grip.Corner) return fit(area.copy(left = area.left + x, top = area.top + y))
        val (left, width) = side(area.left, area.width, x, grip.end, leastWidth)
        val (top, height) = side(area.top, area.height, y, grip.foot, leastHeight)
        return fit(Area(left, top, width, height))
    }

    private fun side(
        start: Double,
        length: Double,
        by: Double,
        atEnd: Boolean,
        shortest: Double,
    ): Pair<Double, Double> {
        val end = start + length
        if (atEnd) return start to (length + by).coerceIn(shortest, maxOf(shortest, 1 - start))
        val moved = (start + by).coerceIn(0.0, maxOf(0.0, end - shortest))
        return moved to end - moved
    }

    /** The [area] with each side longer by so many [pixels], or shorter, around the same middle. */
    fun grown(
        area: Area,
        pixels: Float,
    ): Area {
        val across = pixels.toDouble() / photo.width
        val down = pixels.toDouble() / photo.height
        val grown = Area(area.left - across / 2, area.top - down / 2, area.width + across, area.height + down)
        return fit(grown)
    }
}
