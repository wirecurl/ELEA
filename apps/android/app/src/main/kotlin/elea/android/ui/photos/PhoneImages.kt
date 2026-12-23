package elea.android.ui.photos

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.os.CancellationSignal
import android.util.Size
import elea.media.MediaKind
import elea.media.MediaStoreIndex
import elea.store.Phone
import elea.store.PhoneFile
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withContext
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
        if (file.kind == MediaKind.VIDEO) return thumbnail(file, VIDEO_PIXELS)
        val type = file.mimeType
        if (type != null && !ImageDecoder.isMimeTypeSupported(type)) return null
        return unlessUnreadable { decodeWithin(source(file), bytes) }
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

    private fun source(file: PhoneFile) = ImageDecoder.createSource(resolver, uri(file))

    private fun uri(file: PhoneFile) = MediaStoreIndex.uriOf(file.media, file.kind)

    private companion object {
        const val VIDEO_PIXELS = 2048
    }
}

/** What [read] gets from a file of the phone; null when that is gone, damaged or no longer allowed to be read. */
private inline fun <T> unlessUnreadable(read: () -> T): T? =
    try {
        read()
    } catch (_: IOException) {
        null
    } catch (_: SecurityException) {
        null
    }
