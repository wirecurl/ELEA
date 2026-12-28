package elea.android.ui.photos.edit

import android.app.ActivityManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.Canvas
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.core.graphics.createBitmap
import androidx.exifinterface.media.ExifInterface
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.decodeWithin
import elea.android.ui.photos.decoding
import elea.android.ui.photos.unlessUnreadable
import elea.core.ApiException
import elea.core.PhotoSize
import elea.core.RetouchSpot
import elea.engine.Part
import elea.engine.Retouching
import elea.store.Asset
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.File
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import android.graphics.Rect as AndroidRect

/**
 * What part of the memory of a phone a close-up may take, and the most pixels of one: 32 MB, for a moment three times
 * that, as it is read into the memory of the app and the one before it still shows, and four times as much with spots.
 */
private const val SHARE = 256
private const val MOST_PIXELS = 8_000_000L

/** Of a pixel. */
private const val BYTES = 4

/** From here on a close-up has no more to show than the preview. */
private const val COARSEST = 16

/** How the shape of a file may differ from that of its preview, which has been rounded to whole pixels. */
private const val CROOKED = 0.02f

/** Read around a part: what its noise and sharpness depend on, and some for when that moves a little. */
private const val MARGIN = 2 * REACH

private val Whole = Rect(0f, 0f, 1f, 1f)

/**
 * The file of an [asset] without its edit, on the phone or from the server, in the colours of its [preview]. For one that
 * this phone cannot read, such as most RAWs, it is the JPEG in full size that the server makes of it.
 */
internal class CloseUpFile(
    private val context: Context,
    private val library: Library,
    private val asset: Asset,
    private val preview: Bitmap,
) : AutoCloseable {
    private val space = preview.colorSpace.toDraw()
    private val phone = PhoneImages(context, library.phone)
    private val isReadable =
        !asset.file.isRaw && asset.file.mimeType?.let(ImageDecoder::isMimeTypeSupported) == true

    /** The most pixels to have in the memory. */
    val most =
        ActivityManager
            .MemoryInfo()
            .also { context.getSystemService(ActivityManager::class.java).getMemoryInfo(it) }
            .run { minOf(totalMem / SHARE / BYTES, MOST_PIXELS) }
            .toInt()
    private val opening = Mutex()
    private var parts: Parts? = null
    private var isWhole = false

    /** Gives [onRead] what [cut] shows of a photo of this [size] and some more, unless the file cannot be had. */
    suspend fun read(
        cut: Cut,
        size: PhotoSize,
        onRead: (CloseUp) -> Unit,
    ) {
        // Without the graphics chip, light and colour are drawn on all of the photo.
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            val parts = unlessRefused { parts() }
            val read = withContext(decoding) { parts?.read(cut.grown(most, size), space)?.also(onRead) }
            if (read != null) return
        }
        whole()?.let { onRead(CloseUp(Cut(Whole, every = 1), it, Lie.whole(it.width, it.height))) }
    }

    /** What this has read with [spots] on it, going on from the [last] one; null when it cannot be read what they show. */
    suspend fun retouched(
        closeUp: CloseUp,
        spots: List<RetouchSpot>,
        last: RetouchedCloseUp?,
    ): RetouchedCloseUp? {
        if (closeUp.start == null) return withContext(decoding) { closeUp.retouched(spots, last) }
        val parts = unlessRefused { parts() }
        return withContext(decoding) { parts?.retouched(closeUp, closeUp.start, spots, last, space) }
    }

    /**
     * Each pixel of an [area] of the photo as it shows, which goes from 0 to 1 across and down, and of what is around it,
     * with [spots] on them; null when Android cannot read them. Fails with an [ApiException] when only the server has
     * the file and cannot be asked.
     */
    suspend fun pixels(
        area: Rect,
        spots: List<RetouchSpot>,
    ): Excerpt? {
        val parts = parts()
        return withContext(decoding) { parts?.pixels(area, spots, space) }
    }

    /** Null when Android reads the file only as a whole, if at all. */
    private suspend fun parts(): Parts? =
        opening.withLock {
            if (parts == null && !isWhole) {
                parts = open()
                isWhole = parts == null
            }
            parts
        }

    private suspend fun open(): Parts? {
        if (isReadable) {
            phone.uneditedFile(asset.key)?.use { partsOf(it) }?.let { return it }
            library.unedited(asset.key, Rendition.ORIGINAL)?.let { file -> partsOf(file)?.let { return it } }
        }
        return library.fullSize(asset.key)?.let { partsOf(it) }
    }

    private suspend fun partsOf(file: File) =
        ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use { partsOf(it) }

    private suspend fun partsOf(file: ParcelFileDescriptor) = withContext(decoding) { Parts.of(file, preview) }

    private suspend fun whole(): Bitmap? {
        if (isReadable) {
            phone.unedited(asset.key, most * BYTES, space)?.let { return it }
            wholeOf { library.unedited(asset.key, Rendition.ORIGINAL) }?.let { return it }
        }
        return wholeOf { library.fullSize(asset.key) }
    }

    /** Without the server it is tried again with the next move. */
    private suspend fun wholeOf(load: suspend () -> File?): Bitmap? =
        unlessRefused { load() }?.let { decodeWithin(ImageDecoder.createSource(it), most * BYTES, space) }

    override fun close() {
        parts?.close()
    }
}

/** A file of which Android reads any part by itself. */
private class Parts(
    private val decoder: BitmapRegionDecoder,
    private val posture: Posture,
) : AutoCloseable {
    /** The photo as it shows. */
    private val size = with(decoder) { if (posture.swaps) PhotoSize(height, width) else PhotoSize(width, height) }

    /** By fewer pixels than [cut] has if there is no memory for those; null if it cannot be read. */
    fun read(
        cut: Cut,
        space: ColorSpace,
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

    /** A [closeUp] that begins at [start] of this file with [spots] on it, which lie on the photo as it shows. */
    fun retouched(
        closeUp: CloseUp,
        start: IntOffset,
        spots: List<RetouchSpot>,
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

        fun own(spots: List<RetouchSpot>) =
            spots.map { posture.inFile(it, wide = size.width / long, high = size.height / long) }
        val begin = { before: List<RetouchSpot>? -> Retouching.of(own(spots), width, height, at, before?.let(::own)) }
        return closeUp.retouched(spots, last, at, begin) { read(it, every, space) }
    }

    fun pixels(
        area: Rect,
        spots: List<RetouchSpot>,
        space: ColorSpace,
    ): Excerpt? {
        val part = pixelsOf(area, IntSize(size.width, size.height)).run { Part(left, top, right, bottom) }
        val at = part.grown(MARGIN, size)
        val pixels = upright(at, space) ?: return null
        return Excerpt(pixels, at, size).with(spots) { upright(it, space) }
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
        ): Parts? =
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
                if (isRight) Parts(decoder, posture) else null.also { decoder.recycle() }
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
