package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.Canvas
import androidx.compose.runtime.snapshotFlow
import elea.android.ui.photos.decoding
import elea.engine.Colour
import elea.engine.Part
import elea.engine.Refining
import elea.engine.Setting
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.min

/** What takes noise from a photo or makes it sharper, and what more there is to say about that. */
internal val REFINES = listOf(Setting.SHARPNESS, Setting.NOISE, Setting.COLOUR_NOISE)
internal val SHAPE_OF_SHARPNESS = listOf(Setting.SHARPNESS_RADIUS, Setting.SHARPNESS_PROTECTION)

/** How long noise and sharpness stay as they are before all of the photo gets them, in milliseconds. */
private const val STAY = 200L

/** The most pixels around a part of a photo that its noise and sharpness depend on. */
internal const val REACH = 64

/** What of it is drawn before light and colour, and only that; null when that is nothing. */
internal val Colour.refinement: Colour?
    get() =
        if (REFINES.all { this[it] == 0.0 }) {
            null
        } else {
            (REFINES + SHAPE_OF_SHARPNESS).fold(Colour.PLAIN) { only, setting -> only.with(setting, this[setting]) }
        }

/**
 * Keeps [Source.Ready.refined] at the photo with its spots and what [wanted] says, until it is cancelled. While something
 * else [shows][showsElsewhere] what that does, it follows once that stays.
 */
internal suspend fun Source.Ready.refine(
    wanted: () -> Colour?,
    showsElsewhere: () -> Boolean,
) = coroutineScope {
    val settled = MutableStateFlow(wanted())
    launch {
        snapshotFlow(wanted).collectLatest {
            if (it != null && refined != null && showsElsewhere()) delay(STAY)
            settled.value = it
        }
    }
    var last: Refined? = null
    combine(settled, snapshotFlow { retouched to retouched.closeUp }, ::Pair).conflate().collect { (colour, photo) ->
        val (negative, closeUp) = photo
        if (colour == null) {
            last = null
            refined = null
            return@collect
        }
        val known = last?.takeIf { it.colour == colour && it.of === negative }
        val whole =
            known?.whole ?: withContext(decoding) {
                negative.own.refined(colour, negative.own.width.toDouble() / size.width)?.let {
                    Negative(it.forScreen(), negative.spots, it, unrefined = negative)
                }
            }
        // As on the server, only smaller: a close-up may leave out every other pixel, too.
        val near =
            if (closeUp === known?.near) {
                whole?.closeUp
            } else {
                closeUp?.let { withContext(decoding) { it.refined(colour, size.width) } }
            }
        whole?.closeUp = near
        last = Refined(colour, negative, whole, closeUp)
        refined = whole
    }
}

/** What [whole] was made by and of, and of which close-up the one it has. */
private class Refined(
    val colour: Colour,
    val of: Negative,
    val whole: Negative?,
    val near: CloseUp?,
)

/** With noise and sharpness as in [colour], of a photo that is [wide] in its file; null without the memory for that. */
private suspend fun CloseUp.refined(
    colour: Colour,
    wide: Int,
): CloseUp? {
    val scale = if (start == null) bitmap.width.toDouble() / wide else 1.0 / every
    return bitmap.refined(colour, scale)?.let { CloseUp(cut, it.forScreen(), lie, start, every) }
}

/** This picture, which is [scale] times as large as its file, in the memory of the app; null without room there. */
private suspend fun Bitmap.refined(
    colour: Colour,
    scale: Double,
): Bitmap? =
    try {
        copy(Bitmap.Config.ARGB_8888, true)?.also { it.refine(colour.adjustments, scale) }
    } catch (_: OutOfMemoryError) {
        null
    }

/**
 * Takes the noise from this picture that [adjustments] say and makes it sharper. It is [scale] times as large as its
 * file, can be changed and is in the memory of the app.
 */
internal suspend fun Bitmap.refine(
    adjustments: String,
    scale: Double,
) {
    Refining.of(adjustments, width, height, scale)?.use { refining ->
        val canvas = Canvas(this)
        var last: Pair<Int, Bitmap>? = null
        for (top in 0 until height step STRIP) {
            currentCoroutineContext().ensureActive()
            val part = Part(0, top, width, min(top + STRIP, height))
            val drawn = refining.draw(part, pixels(refining.needs(part))).toBitmap(part.width, part.height, colorSpace)
            // The next strip needs some of the one above it as it was.
            last?.let { (above, strip) -> canvas.drawBitmap(strip, 0f, above.toFloat(), copying) }
            last = top to drawn
        }
        last?.let { (above, strip) -> canvas.drawBitmap(strip, 0f, above.toFloat(), copying) }
    }
}

/** A [part] of the photo out of this excerpt, which has enough around it, as [refining] draws it. */
internal fun Excerpt.refined(
    refining: Refining,
    part: Part,
): Excerpt {
    val pixels = bitmap.pixels(refining.needs(part).within(at))
    return Excerpt(refining.draw(part, pixels).toBitmap(part.width, part.height, bitmap.colorSpace), part, size)
}

/** The same part counted from the corner of an [other] one. */
internal fun Part.within(other: Part) = Part(left - other.left, top - other.top, right - other.left, bottom - other.top)
