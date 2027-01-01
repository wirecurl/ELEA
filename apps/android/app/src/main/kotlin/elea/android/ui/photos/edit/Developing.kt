package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.ColorSpace
import android.graphics.Paint
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withClip
import elea.engine.BrightnessMap
import elea.engine.DetailMap
import elea.engine.Development
import elea.engine.Grain
import elea.engine.LightMap
import elea.engine.Part
import elea.engine.PhotoMap
import elea.engine.Rows
import elea.engine.Space
import elea.engine.SubjectEdges
import elea.engine.TintMap
import elea.engine.Vignette
import java.nio.ByteBuffer
import kotlin.math.min

/** Rows drawn at a time. All pixels of a photo as an array would take much of the little memory an app gets for those. */
internal const val STRIP = 256

internal val SRGB: ColorSpace = ColorSpace.get(ColorSpace.Named.SRGB)
internal val DISPLAY_P3: ColorSpace = ColorSpace.get(ColorSpace.Named.DISPLAY_P3)

/** What the numbers of this space mean. Both are made of red, green and blue. */
internal val Space.rgb: ColorSpace.Rgb
    get() = (if (this == Space.DISPLAY_P3) DISPLAY_P3 else SRGB) as ColorSpace.Rgb

/** The space in which light and colour are drawn, which for a wide one is Display P3 as on the server. */
internal fun ColorSpace?.toDraw(): ColorSpace = if (this != null && isWide) DISPLAY_P3 else SRGB

/** Of a picture decoded into the space that [toDraw] says. */
internal val Bitmap.space: Space get() = if (colorSpace == DISPLAY_P3) Space.DISPLAY_P3 else Space.SRGB

internal val copying = Paint().apply { blendMode = BlendMode.SRC }

/** Calls [work] with the pixels of a strip after the other, in one array for all of them. */
private inline fun Bitmap.strips(work: (Bitmap, ByteArray, Rows) -> Unit) {
    val strip = createBitmap(width, min(STRIP, height), colorSpace = colorSpace ?: SRGB)
    val pixels = ByteArray(strip.byteCount)
    val canvas = Canvas(strip)
    for (first in 0 until height step STRIP) {
        canvas.drawBitmap(this, 0f, -first.toFloat(), copying)
        strip.copyPixelsToBuffer(ByteBuffer.wrap(pixels))
        work(strip, pixels, Rows(first, min(STRIP, height - first), width, height))
    }
    strip.recycle()
}

/** How bright it is where in this photo, which is in the memory of the app. */
internal fun Bitmap.lightMap(): LightMap = LightMap(width, height, space).also(::tell)

/** The detail of this photo, which is in the memory of the app. */
internal fun Bitmap.detailMap(): DetailMap = DetailMap(width, height, space).also(::tell)

/** How bright it is around each place of this photo, which is in the memory of the app. */
internal fun Bitmap.brightnessMap(): BrightnessMap = BrightnessMap(width, height, space).also(::tell)

/** What colour this photo, which is in the memory of the app, has around each place; null without room there. */
internal fun Bitmap.tintMap(): TintMap? {
    val map = TintMap(width, height, space)
    return try {
        map.also(::tell)
    } catch (_: OutOfMemoryError) {
        map.close()
        null
    }
}

/** Where the subject that was [found] in this photo, which is in the memory of the app, has its edges. */
internal fun Bitmap.edgesOf(found: FoundSubject): SubjectEdges =
    checkNotNull(SubjectEdges.of(found.cells, width, height)) { "a picture of that size is a map" }.also(::tell)

private fun Bitmap.tell(map: PhotoMap) = strips { _, pixels, rows -> map.add(pixels, rows) }

/**
 * Gives this photo, which can be changed and is in the memory of the app, other light and colour, with the [codes] of the
 * light behind it for what [is lit][Development.isLit].
 */
internal fun Bitmap.develop(
    development: Development,
    codes: Bitmap? = null,
) = redraw { pixels, rows ->
    val part = Part(0, rows.first, rows.width, rows.first + rows.count)
    development.draw(pixels, rows, codes?.takeIf { development.isLit }?.behind(part, rows.width, rows.height))
}

/** The same pixels in other light and colour, as [develop] has it. */
internal fun Excerpt.developed(
    development: Development,
    codes: Bitmap? = null,
): Excerpt {
    val pixels = bitmap.pixels(Part(0, 0, bitmap.width, bitmap.height))
    val light = codes?.takeIf { development.isLit }?.behind(at, size.width, size.height)
    development.draw(pixels, at, size.width, size.height, light)
    return Excerpt(pixels.toBitmap(bitmap.width, bitmap.height, bitmap.colorSpace), at, size)
}

/** The pixels at a [part] of this picture, which is in the memory of the app. */
internal fun Bitmap.pixels(part: Part): ByteArray {
    val cut = createBitmap(part.width, part.height, colorSpace = colorSpace ?: SRGB)
    Canvas(cut).drawBitmap(this, -part.left.toFloat(), -part.top.toFloat(), copying)
    return ByteArray(cut.byteCount).also { cut.copyPixelsToBuffer(ByteBuffer.wrap(it)) }
}

internal fun ByteArray.toBitmap(
    width: Int,
    height: Int,
    space: ColorSpace?,
): Bitmap =
    createBitmap(width, height, colorSpace = space ?: SRGB).also { it.copyPixelsFromBuffer(ByteBuffer.wrap(this)) }

/**
 * Gives this picture, which is what the crop has left of a photo and can be changed, what comes last in [adjustments]:
 * their vignette, and their grain over that.
 */
internal fun Bitmap.finish(adjustments: String) {
    Vignette.of(adjustments, width, height)?.use { redraw(it::draw) }
    Grain.of(adjustments, width, height)?.use { redraw { pixels, rows -> it.draw(pixels, rows) } }
}

private fun Bitmap.redraw(draw: (ByteArray, Rows) -> Unit) {
    val canvas = Canvas(this)
    strips { strip, pixels, rows ->
        draw(pixels, rows)
        strip.copyPixelsFromBuffer(ByteBuffer.wrap(pixels))
        canvas.withClip(0, rows.first, width, rows.first + rows.count) {
            drawBitmap(strip, 0f, rows.first.toFloat(), copying)
        }
    }
}
