package elea.android.ui.photos.edit

import androidx.compose.runtime.Immutable
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import elea.engine.Pixels
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** How wide a magnifier is at [most], and how far from the edges, from what it enlarges and from a [finger]. */
@Immutable
internal class MagnifierSpace(
    val most: Float,
    val edge: Float,
    val apart: Float,
    val finger: Float,
) {
    companion object {
        fun of(density: Density) =
            with(density) { MagnifierSpace(240.dp.toPx(), 12.dp.toPx(), 20.dp.toPx(), 36.dp.toPx()) }
    }
}

/**
 * Where a magnifier lies on a [stage] that shows what is around a [spot] at [part] of its pixels: beside that, and as
 * large as leaves it uncovered. It makes way for a finger that goes to the side at the height [finger], if one does.
 * Null where it has no room.
 */
internal fun MagnifierSpace.boxFor(
    spot: Offset,
    stage: Size,
    part: Float,
    finger: Float? = null,
): Rect? {
    val whole = Rect(Offset.Zero, stage).deflate(edge)
    val box = boxIn(listOf(whole), spot, part)
    if (finger == null || box == null) return box
    val (above, below) = finger - this.finger to finger + this.finger
    if (box.bottom <= above || box.top >= below) return box
    return boxIn(listOf(whole.copy(bottom = above), whole.copy(top = below)), spot, part) ?: box
}

/** The largest there is room for in one of the [regions], on the side of the [spot] with the most of it. */
private fun MagnifierSpace.boxIn(
    regions: List<Rect>,
    spot: Offset,
    part: Float,
): Rect? =
    regions
        .flatMap { region ->
            // How far each of its sides is from the spot.
            val ways =
                listOf(
                    Offset(-1f, 0f) to spot.x - region.left,
                    Offset(1f, 0f) to region.right - spot.x,
                    Offset(0f, -1f) to spot.y - region.top,
                    Offset(0f, 1f) to region.bottom - spot.y,
                )
            ways.map { (way, room) -> boxTo(way, room, region, spot, part) to room }
        }.filter { (box, _) -> box.width >= 1 }
        .maxWithOrNull(compareBy({ (box, _) -> box.width }, { (_, room) -> room }))
        ?.first

private fun MagnifierSpace.boxTo(
    way: Offset,
    room: Float,
    region: Rect,
    spot: Offset,
    part: Float,
): Rect {
    // Half of what it enlarges lies between the spot and it.
    val side = max(minOf(most, (room - apart) / (1 + part / 2), min(region.width, region.height)), 0f)
    val far = side * part / 2 + apart + side / 2
    val middle = spot + way * far
    val x = middle.x.coerceIn(region.left + side / 2, max(region.right - side / 2, region.left + side / 2))
    val y = middle.y.coerceIn(region.top + side / 2, max(region.bottom - side / 2, region.top + side / 2))
    return Rect(Offset(x, y), side / 2)
}

/** How many places are looked at across and down, within which part of what shows. */
private const val PLACES = 13
private const val INNER = 0.8f

/** How far around each, as a part of the longer side of the picture. */
private const val AROUND = 0.015f

/** How much less a place in a corner counts than one in the middle. */
private const val LESS = 0.8f

/**
 * The place with the most contrast near the middle of [seen], a part of the frame that a crop is measured in, as [way]
 * leads from there to the photo, which goes from 0 to 1 across and down and of which this is a small picture.
 */
internal fun Pixels.contrastPlace(
    seen: Rect,
    way: (Offset) -> Offset,
): Offset {
    val steps = List(PLACES) { (2f * it / (PLACES - 1) - 1) * INNER }
    val places =
        steps.flatMap { down ->
            steps.map { across ->
                val at = way(seen.center + Offset(across * seen.width / 2, down * seen.height / 2))
                at to contrastAt(at) * (1 - LESS * (across * across + down * down) / 2)
            }
        }
    val best = places.maxBy { (_, worth) -> worth }
    // Of an even photo it is the middle.
    return if (best.second > 0) best.first else places[places.size / 2].first
}

/** How much the light differs from pixel to pixel around a place: what is out of focus has little of that. */
private fun Pixels.contrastAt(place: Offset): Float {
    val reach = max(1, (AROUND * max(width, height)).roundToInt())

    // Each is compared with the next one, which the last has none of.
    fun around(
        part: Float,
        length: Int,
    ): IntRange {
        val at = (part * length).toInt().coerceIn(0, length - 1)
        return max(at - reach, 0) until min(at + reach + 1, length - 1)
    }
    val (across, down) = around(place.x, width) to around(place.y, height)
    var sum = 0f
    for (row in down) {
        for (column in across) {
            val light = lightAt(column, row)
            sum += abs(light - lightAt(column + 1, row)) + abs(light - lightAt(column, row + 1))
        }
    }
    return sum / max(across.count() * down.count(), 1)
}

private fun Pixels.lightAt(
    column: Int,
    row: Int,
): Float {
    val first = (row * width + column) * Int.SIZE_BYTES

    fun channel(index: Int) = bytes[first + index].toUByte().toFloat()
    return 0.299f * channel(0) + 0.587f * channel(1) + 0.114f * channel(2)
}
