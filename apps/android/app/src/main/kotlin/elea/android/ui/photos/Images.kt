package elea.android.ui.photos

import android.app.ActivityManager
import android.content.Context
import android.graphics.Bitmap
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import elea.android.ui.photos.edit.DISPLAY_P3
import elea.android.ui.photos.edit.unlessRefused
import elea.core.ApiException
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import kotlin.math.ceil
import kotlin.math.sqrt

/** Decoding many images at once must leave room for the threads that draw. */
internal val decoding = Dispatchers.Default.limitedParallelism(4)

/**
 * For the types [HELD_WHOLE], of which Android has all pixels in memory with 16 bytes each, however few are asked for, and
 * for which it needs one of the few decoders of the chip: several at once fail or push other apps out of memory.
 */
internal val oneByOne = Dispatchers.Default.limitedParallelism(1)

internal val HELD_WHOLE = setOf("image/heic", "image/heif", "image/avif")

/** Smaller images are drawn faster, and in greater numbers than the graphics chip likes to have open. */
internal const val HARDWARE_FROM = 128

/** A decode without a limit: the server has limited the size already. */
internal const val WHOLE = Int.MAX_VALUE

/** Enough for a preview that fills the screen of a phone. */
internal const val PREVIEW_BYTES = 16_000_000

/** Thumbnails of the library's assets, as bitmaps, up to [most] bytes of them or what suits the phone. */
internal fun thumbnails(
    context: Context,
    library: Library,
    scope: CoroutineScope,
    most: Long = 256L shl 20,
): ImageLoader<Bitmap> = bitmaps(context, ThumbnailSource(library, PhoneImages(context, library.phone)), scope, most)

/** The images of a [source], as [thumbnails] has those of the library. */
internal fun bitmaps(
    context: Context,
    source: ImageSource<Bitmap>,
    scope: CoroutineScope,
    most: Long = 256L shl 20,
): ImageLoader<Bitmap> {
    val limit = (memoryOf(context) / 32).coerceIn(64L shl 20, most)
    return ImageLoader(scope, source, limit) { it.allocationByteCount }
}

/** All the memory of the phone, in bytes: bitmaps are not part of what Android gives an app by its class. */
internal fun memoryOf(context: Context): Long =
    ActivityManager
        .MemoryInfo()
        .also { context.getSystemService(ActivityManager::class.java).getMemoryInfo(it) }
        .totalMem

private class ThumbnailSource(
    private val library: Library,
    private val phone: PhoneImages,
) : ImageSource<Bitmap> {
    override suspend fun find(
        key: Long,
        pixels: Int,
    ) = keptThumbnail(library, phone, key, pixels)

    override suspend fun fetch(
        key: Long,
        pixels: Int,
    ) = thumbnail(library, key, pixels, fetch = true)
}

/** The thumbnail of a photo about [pixels] wide and high at least; null while there is none to be had. */
internal suspend fun thumbnailOf(
    library: Library,
    phone: PhoneImages,
    key: Long,
    pixels: Int,
): Bitmap? = keptThumbnail(library, phone, key, pixels) ?: thumbnail(library, key, pixels, fetch = true)

private suspend fun keptThumbnail(
    library: Library,
    phone: PhoneImages,
    key: Long,
    pixels: Int,
) = thumbnail(library, key, pixels, fetch = false) ?: phone.thumbnail(key, pixels)

private suspend fun thumbnail(
    library: Library,
    key: Long,
    pixels: Int,
    fetch: Boolean,
): Bitmap? =
    try {
        library.image(key, Rendition.THUMBNAIL, fetch)?.let { decode(it, pixels) }
    } catch (_: ApiException) {
        // The timeline says when the server is out of reach; a tile keeps its placeholder.
        null
    }

/**
 * The preview of an asset in at most so many [bytes], for which the [phone]'s own file comes before what only the server
 * has; null when there is none. Fails with an [ApiException] when the server had to be asked and did not answer.
 */
internal suspend fun previewOf(
    library: Library,
    phone: PhoneImages,
    key: Long,
    fetch: Boolean = true,
    bytes: Int = PREVIEW_BYTES,
): Bitmap? {
    suspend fun read(file: File) =
        if (bytes < PREVIEW_BYTES) decodeWithin(ImageDecoder.createSource(file), bytes) else decode(file, WHOLE)
    return library.image(key, Rendition.PREVIEW, fetch = false)?.let { read(it) }
        ?: phone.picture(key, minOf(bytes, PREVIEW_BYTES))
        ?: if (fetch) library.image(key, Rendition.PREVIEW)?.let { read(it) } else null
}

/** The preview of the photo without its edit, as [previewOf] has that of what it shows. */
internal suspend fun uneditedOf(
    library: Library,
    phone: PhoneImages,
    key: Long,
): Bitmap? =
    library.wide(key, fetch = false)?.let { decode(it, WHOLE, DISPLAY_P3) }
        ?: library.unedited(key, Rendition.PREVIEW, fetch = false)?.let { decode(it, WHOLE) }
        ?: phone.toEdit(key, PREVIEW_BYTES)
        ?: library.unedited(key, Rendition.PREVIEW)?.let { decode(it, WHOLE) }

/**
 * The same in all the colours that the server draws an edit from; null for a photo without any beyond sRGB, and while the
 * server would have to be asked and does not answer.
 */
internal suspend fun wideOf(
    library: Library,
    phone: PhoneImages,
    key: Long,
): Bitmap? =
    when (phone.isWide(key)) {
        true -> phone.toEdit(key, PREVIEW_BYTES)
        false -> null
        null -> unlessRefused { library.wide(key) }?.let { decode(it, WHOLE, DISPLAY_P3) }
    }

/** The preview of the photo as it was taken, as [previewOf] has that of what it shows; null when it shows as that. */
internal suspend fun originalOf(
    library: Library,
    phone: PhoneImages,
    key: Long,
): Bitmap? =
    library.original(key, Rendition.PREVIEW, fetch = false)?.let { decode(it, WHOLE) }
        ?: phone.original(key, PREVIEW_BYTES)
        ?: library.original(key, Rendition.PREVIEW)?.let { decode(it, WHOLE) }

/** Reads an image at least [pixels] wide and high, or in full if it is smaller, into [space], if any; null if it cannot. */
internal suspend fun decode(
    file: File,
    pixels: Int,
    space: ColorSpace? = null,
): Bitmap? =
    withContext(decoding) {
        try {
            decode(ImageDecoder.createSource(file), pixels, space)
        } catch (_: IOException) {
            // A damaged file would be damaged the next time as well.
            file.delete()
            null
        }
    }

/** The same of one that is in memory alone. */
internal suspend fun decode(
    image: ByteArray,
    pixels: Int,
): Bitmap? =
    withContext(decoding) {
        try {
            decode(ImageDecoder.createSource(ByteBuffer.wrap(image)), pixels)
        } catch (_: IOException) {
            null
        }
    }

internal fun decode(
    source: ImageDecoder.Source,
    pixels: Int,
    space: ColorSpace? = null,
): Bitmap =
    ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
        space?.let(decoder::setTargetColorSpace)
        val sample = (minOf(info.size.width, info.size.height) / pixels).coerceAtLeast(1)
        decoder.setTargetSampleSize(sample)
        if (pixels < HARDWARE_FROM) decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
    }

/** Reads an image into at most [bytes], smaller than it is if need be; null if the phone cannot read it. */
internal suspend fun decodeWithin(
    source: ImageDecoder.Source,
    bytes: Int,
    space: ColorSpace? = null,
    dispatcher: CoroutineDispatcher = decoding,
): Bitmap? =
    withContext(dispatcher) {
        try {
            // Photos with more than 8 bits a channel take twice as much, which shows only afterwards.
            generateSequence(4) { it * 2 }
                .map { perPixel -> decode(source, bytes / perPixel.toDouble(), space) }
                .first { it.allocationByteCount <= bytes }
        } catch (_: IOException) {
            null
        }
    }

private fun decode(
    source: ImageDecoder.Source,
    pixels: Double,
    space: ColorSpace?,
): Bitmap =
    ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
        space?.let(decoder::setTargetColorSpace)
        val size = info.size.width.toDouble() * info.size.height
        decoder.setTargetSampleSize(ceil(sqrt(size / pixels)).toInt().coerceAtLeast(1))
    }
