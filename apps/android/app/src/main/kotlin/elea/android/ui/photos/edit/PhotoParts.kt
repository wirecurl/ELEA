package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Canvas
import android.graphics.ColorSpace
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.core.graphics.createBitmap
import androidx.exifinterface.media.ExifInterface
import elea.android.ui.photos.unlessUnreadable
import elea.core.PhotoSize
import elea.core.Retouch
import elea.engine.EyeFound
import elea.engine.EyeSearch
import elea.engine.Part
import elea.engine.Retouching
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import android.graphics.Rect as AndroidRect

/** From here on a close-up has no more to show than the preview. */
private const val COARSEST = 16

/** How the shape of a file may differ from that of its preview, which has been rounded to whole pixels. */
private const val CROOKED = 0.02f

/** Read around a part: what its noise and sharpness depend on, and some for when that moves a little. */
private const val MARGIN = 2 * REACH

/** A file of which Android reads any part by itself. */
internal class PhotoParts(
    private val decoder: BitmapRegionDecoder,
    private val posture: Posture,
) : AutoCloseable {
    /** The photo as it shows. */
    val size = with(decoder) { if (posture.swaps) PhotoSize(height, width) else PhotoSize(width, height) }

    /**
     * What [cut] shows, in [space] unless in the colours of the file, and by fewer pixels than it has if there is no memory
     * for those; null if it cannot be read.
     */
    fun read(
        cut: Cut,
        space: ColorSpace? = null,
        every: Int = cut.every,
    ): CloseUp? {
        val file = IntSize(decoder.width, decoder.height)
        val pixels = pixelsOf(posture.inFile(cut.area), file, every)
        val options =
            BitmapFactory.Options().apply {
                inSampleSize = every
                inPreferredColorSpace = space
                // Only the graphics chip needs it.
                inPreferredConfig = Bitmap.Config.HARDWARE
            }
        val bitmap =
            try {
                decoder.decodeRegion(pixels.run { AndroidRect(left, top, right, bottom) }, options)
            } catch (_: OutOfMemoryError) {
                return if (every < COARSEST) read(cut, space, every * 2) else null
            } ?: return null
        val lie = posture.lie(pixels, file, IntSize(bitmap.width, bitmap.height))
        return CloseUp(cut, bitmap, lie, IntOffset(pixels.left / every, pixels.top / every), every)
    }

    /** A [closeUp] that begins at [start] of this file with [retouch] on it, which lies on the photo as it shows. */
    fun retouched(
        closeUp: CloseUp,
        start: IntOffset,
        retouch: Retouch,
        last: RetouchedCloseUp?,
        space: ColorSpace,
    ): RetouchedCloseUp? {
        val every = closeUp.every
        // As if all of the file had been read by every so many pixels.
        val (width, height) = max(decoder.width / every, 1) to max(decoder.height / every, 1)
        val right = min(start.x + closeUp.bitmap.width, width)
        val bottom = min(start.y + closeUp.bitmap.height, height)
        val long = max(decoder.width, decoder.height).toDouble()
        val at = Part(start.x, start.y, right, bottom)

        fun own(retouch: Retouch) = posture.inFile(retouch, wide = size.width / long, high = size.height / long)
        val begin = { before: Retouch? -> Retouching.of(own(retouch), width, height, at, before?.let(::own)) }
        return closeUp.retouched(retouch, last, at, begin) { read(it, every, space) }
    }

    fun pixels(
        area: Rect,
        retouch: Retouch,
        space: ColorSpace,
    ): Excerpt? {
        val part = pixelsOf(area, IntSize(size.width, size.height)).run { Part(left, top, right, bottom) }
        val at = part.grown(MARGIN, size)
        val pixels = upright(at, space) ?: return null
        return Excerpt(pixels, at, size).with(retouch) { upright(it, space) }
    }

    fun eyeAt(
        search: EyeSearch,
        space: ColorSpace,
    ): EyeFound? {
        val part = search.area(size.width, size.height)
        val picture = upright(part, space) ?: return null
        val pixels = picture.pixels(Part(0, 0, part.width, part.height))
        picture.recycle()
        return search.run(pixels, part, size.width, size.height)
    }

    /** The pixels at a [part] of the photo as it shows, in the memory of the app. */
    private fun upright(
        part: Part,
        space: ColorSpace,
    ): Bitmap? {
        val own = posture.inFile(part, size.width, size.height)
        val bitmap = read(own, every = 1, space) ?: return null
        if (posture == Posture.of(ExifInterface.ORIENTATION_NORMAL)) return bitmap
        val read = own.run { IntRect(left, top, right, bottom) }
        val lie = posture.lie(read, IntSize(decoder.width, decoder.height), IntSize(own.width, own.height))
        val matrix = lie.matrix(size).apply { postTranslate(-part.left.toFloat(), -part.top.toFloat()) }
        val turned = createBitmap(part.width, part.height, colorSpace = space)
        Canvas(turned).drawBitmap(bitmap, matrix, copying)
        bitmap.recycle()
        return turned
    }

    private fun read(
        part: Part,
        every: Int,
        space: ColorSpace,
    ): Bitmap? {
        val options =
            BitmapFactory.Options().apply {
                inSampleSize = every
                inPreferredColorSpace = space
            }
        val area = part.run { AndroidRect(left * every, top * every, right * every, bottom * every) }
        val bitmap = decoder.decodeRegion(area, options)
        return bitmap?.takeIf { it.width >= part.width && it.height >= part.height }
    }

    override fun close() = decoder.recycle()

    companion object {
        /** Null if Android cannot read parts of [file], or if it is not of the shape of its [preview]. */
        fun of(
            file: ParcelFileDescriptor,
            preview: Bitmap,
        ): PhotoParts? =
            unlessUnreadable {
                val exif = ExifInterface(file.fileDescriptor)
                val orientation =
                    exif.getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_UNDEFINED)
                val posture = Posture.of(orientation)
                val decoder = decoderOf(file) ?: return null
                val (width, height) =
                    if (posture.swaps) decoder.height to decoder.width else decoder.width to decoder.height
                val shape = width.toFloat() / height * preview.height / preview.width
                val isRight = abs(shape - 1) < CROOKED && decoder.reads()
                if (isRight) PhotoParts(decoder, posture) else null.also { decoder.recycle() }
            }

        /** That a decoder opens a HEIC does not mean that the chip of the phone can take one of its size. */
        private fun BitmapRegionDecoder.reads() =
            decodeRegion(AndroidRect(0, 0, 1, 1), BitmapFactory.Options())?.recycle() != null

        private fun decoderOf(file: ParcelFileDescriptor): BitmapRegionDecoder? =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                BitmapRegionDecoder.newInstance(file)
            } else {
                @Suppress("DEPRECATION")
                BitmapRegionDecoder.newInstance(file.fileDescriptor, false)
            }
    }
}

/** With up to so [many] pixels around it as there are in a photo of this [size]. */
private fun Part.grown(
    many: Int,
    size: PhotoSize,
) = Part(
    max(left - many, 0),
    max(top - many, 0),
    min(right + many, size.width),
    min(bottom + many, size.height),
)
