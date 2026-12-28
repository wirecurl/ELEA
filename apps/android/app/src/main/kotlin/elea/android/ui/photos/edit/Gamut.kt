package elea.android.ui.photos.edit

import android.graphics.ColorSpace
import kotlin.math.abs

/** Whether it has colours beyond sRGB. */
internal val ColorSpace.isWide: Boolean
    get() = isWideGamut || (this is ColorSpace.Rgb && areWide(primaries))

/**
 * Whether [primaries], each with its x and y, reach further than those of sRGB. Android calls Display P3 no wide gamut
 * when it stands in a file as the server writes it, with the primaries as they are under D50.
 */
internal fun areWide(primaries: FloatArray): Boolean = areaOf(primaries) > WIDER * SRGB_AREA

private fun areaOf(primaries: FloatArray): Float {
    val (redX, redY, greenX, greenY, blueX) = primaries
    val blueY = primaries[5]
    return abs((greenX - redX) * (blueY - redY) - (blueX - redX) * (greenY - redY)) / 2
}

private const val SRGB_AREA = 0.11205f

/** Leaves room for sRGB under another white. */
private const val WIDER = 1.1f
