package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.Canvas
import elea.engine.Part
import elea.engine.Refining
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlin.math.min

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

/** The same part counted from the corner of an [other] one. */
internal fun Part.within(other: Part) = Part(left - other.left, top - other.top, right - other.left, bottom - other.top)
