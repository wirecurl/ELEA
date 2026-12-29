package elea.android.ui.photos.trim

import android.content.Context
import android.graphics.Bitmap
import android.media.MediaDataSource
import android.media.MediaMetadataRetriever
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.produceState
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import elea.android.ui.photos.viewer.phoneCodecs
import elea.core.ApiException
import elea.media.MediaStoreIndex
import elea.store.Library
import elea.store.VideoBytes
import elea.store.VideoExtent
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flow
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.suspendCancellableCoroutine
import java.io.IOException

/**
 * So many pictures of all of the video with this [key], evenly from its beginning to its end, as they come; null for
 * one that is not there. Without a [count] there are none.
 */
@Composable
internal fun rememberFilm(
    library: Library,
    key: Long,
    wholeMs: Long,
    count: Int?,
    height: Int,
): State<List<ImageBitmap?>> {
    val context = LocalContext.current.applicationContext
    return produceState(emptyList(), library, key, count) {
        value = emptyList()
        if (count == null) return@produceState
        filmOf(context, library, key, timesOf(count, wholeMs), height).collect { value += it?.asImageBitmap() }
    }
}

/** The middles of so many equal parts of a video, in milliseconds. */
internal fun timesOf(
    count: Int,
    wholeMs: Long,
): List<Long> = List(count) { (2L * it + 1) * wholeMs / (2 * count) }

private fun filmOf(
    context: Context,
    library: Library,
    key: Long,
    times: List<Long>,
    height: Int,
): Flow<Bitmap?> =
    flow {
        var missing = times
        library.phone.video(key)?.let { file ->
            val uri = MediaStoreIndex.uriOf(file.media, file.kind)
            pictures(missing, height, open = { setDataSource(context, uri) }) {
                emit(it)
                missing = missing.drop(1)
            }
        }
        if (missing.isEmpty()) return@flow
        val video =
            try {
                library.video(key, phoneCodecs(), extent = VideoExtent.WHOLE)
            } catch (_: ApiException) {
                null
            } ?: return@flow
        VideoBytes(library.calls, video).use { bytes ->
            pictures(missing, height, open = { setDataSource(Served(bytes)) }, stop = bytes::close) { emit(it) }
        }
    }.flowOn(Dispatchers.IO)

/** Hands the pictures at these [times] to [onPicture], unless the file that is to [open] cannot be read. */
private suspend fun pictures(
    times: List<Long>,
    height: Int,
    open: MediaMetadataRetriever.() -> Unit,
    stop: () -> Unit = {},
    onPicture: suspend (Bitmap?) -> Unit,
) {
    MediaMetadataRetriever().use { film ->
        val isOpen = stoppable(stop) { unlessUnreadable { film.open() } } != null
        if (!isOpen) return
        for (time in times) onPicture(stoppable(stop) { unlessUnreadable { film.pictureAt(time, height) } })
    }
}

private fun MediaMetadataRetriever.pictureAt(
    time: Long,
    height: Int,
): Bitmap? =
    // It fits into the box, which is wide enough for all but the widest videos.
    getScaledFrameAtTime(time * 1000, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, height * 4, height)

private inline fun <T> unlessUnreadable(read: () -> T): T? =
    try {
        read()
    } catch (_: RuntimeException) {
        // What Android throws for a file it cannot read, or that is gone.
        null
    }

/** Does [work] that knows nothing of coroutines, and has [stop] end it once nobody wants it any more. */
private suspend fun <T> stoppable(
    stop: () -> Unit,
    work: () -> T,
): T =
    suspendCancellableCoroutine { continuation ->
        continuation.invokeOnCancellation { stop() }
        continuation.resumeWith(runCatching(work))
    }

private class Served(
    private val bytes: VideoBytes,
) : MediaDataSource() {
    @Throws(IOException::class)
    override fun readAt(
        position: Long,
        buffer: ByteArray,
        offset: Int,
        size: Int,
    ): Int = bytes.read(position, buffer, offset, size)

    @Throws(IOException::class)
    override fun getSize(): Long = bytes.size()

    override fun close() = bytes.close()
}
