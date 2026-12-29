package elea.android.ui.photos

import android.content.ContentResolver
import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.util.Size
import elea.android.ui.photos.edit.DISPLAY_P3
import elea.android.ui.photos.edit.isWide
import elea.media.MediaKind
import elea.media.MediaStoreIndex
import elea.store.Phone
import elea.store.PhoneFile
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
import java.io.File
import java.io.IOException

/** Images made from the phone's own files, for the entries of the timeline that have one. */
internal class PhoneImages(
    context: Context,
    private val phone: Phone,
) {
    private val resolver = context.contentResolver

    /** An image about [pixels] wide and high at least; null without a file or if it cannot be read. */
    suspend fun thumbnail(
        key: Long,
        pixels: Int,
    ): Bitmap? {
        val file = phone.picture(key) ?: return null
        // Android fits its thumbnail into the size; twice that covers the tile with all but very long photos.
        val thumbnail = thumbnail(file, 2 * pixels)
        val isLong = thumbnail != null && minOf(thumbnail.width, thumbnail.height) < pixels * 2 / 3
        if (!isLong || file.kind != MediaKind.PHOTO) return thumbnail
        return withContext(decoding) { unlessUnreadable { decode(source(file), pixels) } } ?: thumbnail
    }

    /** The photo in at most [bytes], or a large image of the video; null without a file or if it cannot be read. */
    suspend fun picture(
        key: Long,
        bytes: Int,
    ): Bitmap? {
        val file = phone.picture(key) ?: return null
        return if (file.kind == MediaKind.VIDEO) thumbnail(file, VIDEO_PIXELS) else photo(file, bytes)
    }

    /**
     * The photo without its edit in at most [bytes], in Display P3 if it is [wide][isWide], as only such pixels are
     * edited with all their colours; null without a file or if it cannot be read.
     */
    suspend fun toEdit(
        key: Long,
        bytes: Int,
    ): Bitmap? = unedited(key, bytes, if (isWide(key) == true) DISPLAY_P3 else null)

    /** The photo without its edit in at most [bytes] and in [space], if any; null without a file or if it cannot be read. */
    suspend fun unedited(
        key: Long,
        bytes: Int,
        space: ColorSpace? = null,
    ): Bitmap? = phone.unedited(key)?.let { photo(it, bytes, space) }

    /** Whether the photo without its edit has colours beyond sRGB; null without a file or if it cannot be read. */
    suspend fun isWide(key: Long): Boolean? = phone.unedited(key)?.let { isWide(resolver, it) }

    /** The file of the photo without its edit; null without one or if it cannot be read. */
    suspend fun uneditedFile(key: Long): ParcelFileDescriptor? = phone.unedited(key)?.let { open(it) }

    /** The file with the photo as it shows; null without one or if it cannot be read. */
    suspend fun pictureFile(key: Long): ParcelFileDescriptor? = phone.picture(key)?.let { open(it) }

    private suspend fun open(file: PhoneFile): ParcelFileDescriptor? =
        withContext(decoding) { unlessUnreadable { resolver.openFileDescriptor(uri(file), "r") } }

    /** The photo as it was taken in at most [bytes]; null without a file or if it cannot be read. */
    suspend fun original(
        key: Long,
        bytes: Int,
    ): Bitmap? = phone.original(key)?.let { photo(it, bytes) }

    private suspend fun photo(
        file: PhoneFile,
        bytes: Int,
        space: ColorSpace? = null,
    ): Bitmap? {
        val type = file.mimeType
        if (type != null && !ImageDecoder.isMimeTypeSupported(type)) return null
        val dispatcher = if (type in HELD_WHOLE) oneByOne else decoding
        return unlessUnreadable { decodeWithin(source(file), bytes, space, dispatcher) }
    }

    private suspend fun thumbnail(
        file: PhoneFile,
        fits: Int,
    ): Bitmap? =
        withContext(decoding) {
            // Android makes it on the first call, which takes long for a video; scrolling past must end that.
            val made =
                suspendCancellableCoroutine { continuation ->
                    val signal = CancellationSignal()
                    continuation.invokeOnCancellation { signal.cancel() }
                    val size = Size(fits, fits)
                    val image = runCatching { unlessUnreadable { resolver.loadThumbnail(uri(file), size, signal) } }
                    continuation.resumeWith(image)
                }
            if (made == null || fits < HARDWARE_FROM) made else made.copy(Bitmap.Config.HARDWARE, false) ?: made
        }

    private fun source(file: PhoneFile) = sourceOf(resolver, file)

    companion object {
        private const val VIDEO_PIXELS = 2048

        private fun uri(file: PhoneFile) = MediaStoreIndex.uriOf(file.media, file.kind)

        fun sourceOf(
            resolver: ContentResolver,
            file: PhoneFile,
        ): ImageDecoder.Source = ImageDecoder.createSource(resolver, uri(file))

        /** Whether a photo has colours beyond sRGB, by the head of its [file]; null if that cannot be read. */
        suspend fun isWide(
            resolver: ContentResolver,
            file: PhoneFile,
        ): Boolean? {
            val type = file.mimeType
            if (type != null && !ImageDecoder.isMimeTypeSupported(type)) return null
            val head = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            return withContext(decoding) {
                unlessUnreadable {
                    resolver.openInputStream(uri(file))?.use { BitmapFactory.decodeStream(it, null, head) }
                    head.outColorSpace?.isWide
                }
            }
        }
    }
}

/** A [file] from the server, which others or Android may have deleted since it was asked for; null then. */
internal fun opened(file: File): ParcelFileDescriptor? =
    unlessUnreadable { ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY) }

/** What [read] gets from a file; null when that is gone, damaged or no longer allowed to be read. */
internal inline fun <T> unlessUnreadable(read: () -> T): T? =
    try {
        read()
    } catch (_: IOException) {
        null
    } catch (_: SecurityException) {
        null
    }
