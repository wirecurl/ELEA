package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.runtime.snapshotFlow
import androidx.core.graphics.createBitmap
import elea.android.ui.photos.decoding
import elea.core.RetouchSpot
import elea.engine.Part
import elea.engine.Retouching
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer

/** The most pixels of a file to read at once for patches that a close-up does not have, 8 MB. */
private const val AT_ONCE = 2_000_000

/**
 * Keeps [Source.Ready.retouched] at the photo with the last of the [spots], until it is cancelled. [closely] draws them
 * on a close-up, or gives null when it cannot be told what they show.
 */
internal suspend fun Source.Ready.retouch(
    spots: Flow<List<RetouchSpot>>,
    closely: suspend (CloseUp, List<RetouchSpot>) -> CloseUp?,
) {
    var drawn = retouched
    combine(spots, snapshotFlow { negative.closeUp }, ::Pair).collectLatest { (spots, closeUp) ->
        if (spots.isEmpty()) {
            retouched = negative
            return@collectLatest
        }
        if (drawn.spots != spots) drawn = withContext(decoding) { negative.with(spots) }
        val next = drawn
        // Both at once, or the photo would be blurred for a moment with each new spot.
        next.closeUp = closeUp?.let { closely(it, spots) }
        retouched = next
    }
}

/** The preview with [spots] in place of those it has. */
private fun Negative.with(spots: List<RetouchSpot>): Negative {
    val picture = own.copy(Bitmap.Config.ARGB_8888, true)
    picture.retouch(spots)
    return Negative(picture.forScreen(), spots, picture)
}

/** Draws [spots] on this picture of a whole photo, which can be changed and is in the memory of the app. */
internal fun Bitmap.retouch(spots: List<RetouchSpot>) {
    val whole = Part(0, 0, width, height)
    Retouching.of(spots, width, height)?.use { retouching -> retouching.drawOn(this, whole) { null } }
}

/** The same with [spots]; null when they cannot be its. */
internal fun CloseUp.retouched(spots: List<RetouchSpot>): CloseUp? =
    Retouching.of(spots, bitmap.width, bitmap.height)?.use {
        retouched(it, Part(0, 0, bitmap.width, bitmap.height)) { null }
    }

/** What a [retouching] makes of this close-up, which has the pixels [at] some part of the photo; null as [drawOn] says. */
internal fun CloseUp.retouched(
    retouching: Retouching,
    at: Part,
    read: (Part) -> Bitmap?,
): CloseUp? {
    if (retouching.needs.isEmpty()) return this
    val picture = bitmap.copy(Bitmap.Config.ARGB_8888, true)
    if (!retouching.drawOn(picture, at, read)) return null
    val shown = picture.forScreen()
    if (shown !== picture) picture.recycle()
    return CloseUp(cut, shown, lie, start, every)
}

/**
 * Draws the spots on a [picture] that has the pixels [at] some part of the photo and is in the memory of the app. What
 * they show of the rest is [read]; false when that cannot be, which leaves the picture as it is.
 */
private fun Retouching.drawOn(
    picture: Bitmap,
    at: Part,
    read: (Part) -> Bitmap?,
): Boolean {
    val (here, elsewhere) = needs.partition { it in at }
    here.forEach { tell(it, picture.pixels(it, at)) }
    for ((all, parts) in elsewhere.together(AT_ONCE)) {
        val other = read(all) ?: return false
        parts.forEach { tell(it, other.pixels(it, all)) }
        other.recycle()
    }
    val canvas = Canvas(picture)
    draw { part, pixels ->
        val tile = createBitmap(part.width, part.height, colorSpace = picture.colorSpace ?: SRGB)
        tile.copyPixelsFromBuffer(ByteBuffer.wrap(pixels))
        canvas.drawBitmap(tile, (part.left - at.left).toFloat(), (part.top - at.top).toFloat(), copying)
    }
    return true
}

private operator fun Part.contains(other: Part) =
    other.left >= left && other.top >= top && other.right <= right && other.bottom <= bottom

/** The pixels of a [part] of the photo from this picture, which has those [at] a larger one. */
private fun Bitmap.pixels(
    part: Part,
    at: Part,
): ByteArray {
    val cut = createBitmap(part.width, part.height, colorSpace = colorSpace ?: SRGB)
    Canvas(cut).drawBitmap(this, (at.left - part.left).toFloat(), (at.top - part.top).toFloat(), copying)
    return ByteArray(cut.byteCount).also { cut.copyPixelsToBuffer(ByteBuffer.wrap(it)) }
}

/**
 * These parts, sorted from top to bottom, in as few larger ones around them as have [most] pixels each: each time that a
 * file is read, all above has to be read, too.
 */
internal fun List<Part>.together(most: Int): List<Pair<Part, List<Part>>> {
    val groups = ArrayList<Pair<Part, List<Part>>>()
    for (part in this) {
        val (all, parts) = groups.lastOrNull() ?: (part to emptyList())
        val both =
            Part(
                minOf(all.left, part.left),
                minOf(all.top, part.top),
                maxOf(all.right, part.right),
                maxOf(all.bottom, part.bottom),
            )
        if (parts.isNotEmpty() && both.width.toLong() * both.height <= most) {
            groups[groups.lastIndex] = both to parts + part
        } else {
            groups += part to listOf(part)
        }
    }
    return groups
}

/** This in the memory of the graphics chip, where it is drawn from; the same if there is no room for it. */
private fun Bitmap.forScreen(): Bitmap = copy(Bitmap.Config.HARDWARE, false) ?: this
