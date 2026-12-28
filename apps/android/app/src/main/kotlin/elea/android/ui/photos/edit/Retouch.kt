package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Rect
import androidx.compose.runtime.snapshotFlow
import elea.android.ui.photos.decoding
import elea.core.RetouchSpot
import elea.engine.Part
import elea.engine.Retouching
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.withContext

/** The most pixels of a file to read at once for patches that a close-up does not have, 8 MB. */
private const val AT_ONCE = 2_000_000

/** A close-up with [spots] on it, and in the memory of the app what drawing others takes if it had to be drawn. */
internal class RetouchedCloseUp(
    val ground: CloseUp,
    val spots: List<RetouchSpot>,
    val shown: CloseUp,
    val drawing: Drawing? = null,
) {
    /** The [file] as it is, and the [picture] with the spots. */
    class Drawing(
        val file: Bitmap,
        val picture: Bitmap,
    )
}

/**
 * Keeps [Source.Ready.retouched] at the photo with the last of the [spots], until it is cancelled. [closely] draws them
 * on a close-up, going on from the last one if there is one, or gives null when it cannot be told what they show.
 */
internal suspend fun Source.Ready.retouch(
    spots: Flow<List<RetouchSpot>>,
    closely: suspend (CloseUp, List<RetouchSpot>, RetouchedCloseUp?) -> RetouchedCloseUp?,
) {
    // One of another preview has other colours.
    var drawn = retouched.takeIf { it.unretouched === negative } ?: negative
    var close: RetouchedCloseUp? = null
    // One after the other: while a source is dragged there are new ones all the time, and each has to be seen.
    combine(spots, snapshotFlow { negative.closeUp }, ::Pair).conflate().collect { (spots, closeUp) ->
        if (spots.isEmpty()) {
            retouched = negative
            return@collect
        }
        if (drawn.spots != spots) drawn = withContext(decoding) { negative.with(spots, drawn) }
        if (closeUp !== close?.ground || spots != close?.spots) close = closeUp?.let { closely(it, spots, close) }
        // Both at once, or the photo would be blurred for a moment with each new spot.
        drawn.closeUp = close?.shown
        retouched = drawn
    }
}

/** The preview with [spots] in place of those it has, going on from the [last] one that had some. */
private fun Negative.with(
    spots: List<RetouchSpot>,
    last: Negative,
): Negative {
    val whole = Part(0, 0, own.width, own.height)
    val retouching = Retouching.of(spots, whole.width, whole.height, before = last.spots) ?: return this
    // The last one may still be shown.
    val picture = last.own.copy(Bitmap.Config.ARGB_8888, true)
    retouching.use { it.drawOn(picture, own, whole) { null } }
    return Negative(picture.forScreen(), spots, picture, unretouched = this)
}

/** Draws [spots] on this picture of a whole photo, which can be changed and is in the memory of the app. */
internal fun Bitmap.retouch(spots: List<RetouchSpot>) {
    val whole = Part(0, 0, width, height)
    Retouching.of(spots, width, height)?.use { retouching -> retouching.drawOn(this, this, whole) { null } }
}

/** A close-up of all of the photo with [spots], going on from the [last] one; null when they cannot be its. */
internal fun CloseUp.retouched(
    spots: List<RetouchSpot>,
    last: RetouchedCloseUp?,
): RetouchedCloseUp? {
    val whole = Part(0, 0, bitmap.width, bitmap.height)
    return retouched(spots, last, whole, { Retouching.of(spots, whole.width, whole.height, before = it) }) { null }
}

/**
 * This close-up, which has the pixels [at] some part of the photo, with [spots] as what is [begun][begin] with those it
 * had before or without any draws them; null as [drawOn] says.
 */
internal fun CloseUp.retouched(
    spots: List<RetouchSpot>,
    last: RetouchedCloseUp?,
    at: Part,
    begin: (List<RetouchSpot>?) -> Retouching?,
    read: (Part) -> Bitmap?,
): RetouchedCloseUp? {
    val known = last?.takeIf { it.ground === this && it.drawing != null }
    return begin(known?.spots)?.use { retouching ->
        if (known == null && retouching.needs.isEmpty()) return RetouchedCloseUp(this, spots, this)
        val file = known?.drawing?.file ?: bitmap.copy(Bitmap.Config.ARGB_8888, false)
        val picture = (known?.drawing?.picture ?: file).copy(Bitmap.Config.ARGB_8888, true)
        if (!retouching.drawOn(picture, file, at, read)) return null
        val shown = CloseUp(cut, picture.forScreen(), lie, start, every)
        RetouchedCloseUp(this, spots, shown, RetouchedCloseUp.Drawing(file, picture))
    }
}

/** The same with [spots]; null as [drawOn] says. */
internal fun Excerpt.with(
    spots: List<RetouchSpot>,
    read: (Part) -> Bitmap?,
): Excerpt? {
    if (spots.isEmpty()) return this
    return Retouching.of(spots, size.width, size.height, at)?.use { retouching ->
        val picture = bitmap.copy(Bitmap.Config.ARGB_8888, true)
        if (retouching.drawOn(picture, bitmap, at, read)) Excerpt(picture, at, size) else null
    }
}

/**
 * Draws the spots on a [picture] of the pixels [at] some part of the photo, which has others on it or none, while the
 * [file] has none; both are in the memory of the app. What they show of the rest is [read]; false when that cannot be,
 * which leaves the picture as it is.
 */
private fun Retouching.drawOn(
    picture: Bitmap,
    file: Bitmap,
    at: Part,
    read: (Part) -> Bitmap?,
): Boolean {
    val (here, elsewhere) = needs.partition { it in at }
    here.forEach { tell(it, file.pixels(it, at)) }
    for ((all, parts) in elsewhere.together(AT_ONCE)) {
        val other = read(all) ?: return false
        parts.forEach { tell(it, other.pixels(it, all)) }
        other.recycle()
    }
    val canvas = Canvas(picture)
    if (file !== picture) {
        for (area in areas) {
            val (left, top, right, bottom) = area
            val place = Rect(left - at.left, top - at.top, right - at.left, bottom - at.top)
            canvas.drawBitmap(file, place, place, copying)
        }
    }
    draw { part, pixels ->
        val tile = pixels.toBitmap(part.width, part.height, picture.colorSpace)
        canvas.drawBitmap(tile, (part.left - at.left).toFloat(), (part.top - at.top).toFloat(), copying)
    }
    return true
}

internal operator fun Part.contains(other: Part) =
    other.left >= left && other.top >= top && other.right <= right && other.bottom <= bottom

/** The pixels of a [part] of the photo from this picture, which has those [at] a larger one. */
private fun Bitmap.pixels(
    part: Part,
    at: Part,
): ByteArray = pixels(part.within(at))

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
internal fun Bitmap.forScreen(): Bitmap = copy(Bitmap.Config.HARDWARE, false) ?: this
