package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Paint
import android.graphics.RectF
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.withTransform
import androidx.compose.ui.graphics.nativeCanvas
import androidx.core.graphics.createBitmap
import elea.engine.Colour
import elea.engine.Setting
import elea.engine.Vignette
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.roundToInt

/** The pixels of the longer side of what is laid over a photo: it is smooth enough to be stretched. */
private const val SIDE = 512

internal val SHAPE_OF_VIGNETTE =
    listOf(Setting.VIGNETTE_MIDPOINT, Setting.VIGNETTE_FEATHER, Setting.VIGNETTE_ROUNDNESS)

/**
 * The vignette over a photo in an editor. It goes by what the crop leaves, so it is no part of the photo in the
 * [Darkroom] and only laid over it.
 */
internal class VignetteLayer {
    private data class Shape(
        val amounts: List<Double>,
        val width: Int,
        val height: Int,
    )

    private var made: Pair<Shape, Bitmap>? = null
    private val paint = Paint(Paint.FILTER_BITMAP_FLAG)

    /** Draws the one in [colour] over the [crop], which is turned and mirrored as the [swing] says. */
    fun DrawScope.drawVignette(
        colour: Colour,
        crop: Rect,
        swing: Swing,
    ) {
        val veil = veilOf(colour, crop) ?: return
        paint.color = if (colour[Setting.VIGNETTE] > 0) Color.WHITE else Color.BLACK
        withTransform({
            scale(swing.scale * swing.scaleX, swing.scale, crop.center)
            rotate(swing.degrees, crop.center)
        }) {
            val place = RectF(crop.left, crop.top, crop.right, crop.bottom)
            drawContext.canvas.nativeCanvas.drawBitmap(veil, null, place, paint)
        }
    }

    private fun veilOf(
        colour: Colour,
        crop: Rect,
    ): Bitmap? {
        if (colour[Setting.VIGNETTE] == 0.0 || crop.isEmpty) return null
        val scale = SIDE / max(crop.width, crop.height)
        val (width, height) = listOf(crop.width, crop.height).map { max((it * scale).roundToInt(), 1) }
        val shape = Shape((SHAPE_OF_VIGNETTE + Setting.VIGNETTE).map(colour::get), width, height)
        made?.let { (of, bitmap) -> if (of == shape) return bitmap }
        // The screen may still show the last one, so it stays as it is.
        return Vignette.of(colour.adjustments, width, height)?.use { vignette ->
            createBitmap(width, height, Bitmap.Config.ALPHA_8).also {
                it.copyPixelsFromBuffer(ByteBuffer.wrap(vignette.veil()))
                made = shape to it
            }
        }
    }
}
