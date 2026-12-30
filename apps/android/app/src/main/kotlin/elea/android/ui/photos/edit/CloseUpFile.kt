package elea.android.ui.photos.edit

import android.content.Context
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.compose.ui.geometry.Rect
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.decodeWithin
import elea.android.ui.photos.decoding
import elea.android.ui.photos.memoryOf
import elea.android.ui.photos.opened
import elea.core.ApiException
import elea.core.PhotoSize
import elea.core.Retouch
import elea.engine.EyeFound
import elea.engine.EyeSearch
import elea.store.Asset
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.File

/**
 * What part of the memory of a phone a close-up may take, and the most pixels of one: 32 MB, for a moment three times
 * that, as it is read into the memory of the app and the one before it still shows, and four times as much with spots.
 */
private const val SHARE = 256
private const val MOST_PIXELS = 8_000_000L

/** Of a pixel. */
private const val BYTES = 4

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
    val most = minOf(memoryOf(context) / SHARE / BYTES, MOST_PIXELS).toInt()
    private val opening = Mutex()
    private var parts: PhotoParts? = null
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

    /**
     * What this has read with [retouch] on it, going on from the [last] one; null when not all it takes can be read.
     */
    suspend fun retouched(
        closeUp: CloseUp,
        retouch: Retouch,
        last: RetouchedCloseUp?,
    ): RetouchedCloseUp? {
        if (closeUp.start == null) return withContext(decoding) { closeUp.retouched(retouch, last) }
        val parts = unlessRefused { parts() }
        return withContext(decoding) { parts?.retouched(closeUp, closeUp.start, retouch, last, space) }
    }

    /**
     * Each pixel of an [area] of the photo as it shows, which goes from 0 to 1 across and down, and of what is around it,
     * with [retouch] on them; null when Android cannot read them. Fails with an [ApiException] when only the server has
     * the file and cannot be asked.
     */
    suspend fun pixels(
        area: Rect,
        retouch: Retouch,
    ): Excerpt? {
        val parts = parts()
        return withContext(decoding) { parts?.pixels(area, retouch, space) }
    }

    /** What a [search] finds in the photo; null when its pixels cannot be had. */
    suspend fun eyeAt(search: EyeSearch): EyeFound? {
        val parts = unlessRefused { parts() }
        return withContext(decoding) { parts?.eyeAt(search, space) }
    }

    /** Null when Android reads the file only as a whole, if at all. */
    private suspend fun parts(): PhotoParts? =
        opening.withLock {
            if (parts == null && !isWhole) {
                parts = open()
                isWhole = parts == null
            }
            parts
        }

    private suspend fun open(): PhotoParts? {
        if (isReadable) {
            phone.uneditedFile(asset.key)?.use { partsOf(it) }?.let { return it }
            library.unedited(asset.key, Rendition.ORIGINAL)?.let { file -> partsOf(file)?.let { return it } }
        }
        return library.fullSize(asset.key)?.let { partsOf(it) }
    }

    private suspend fun partsOf(file: File) = opened(file)?.use { partsOf(it) }

    private suspend fun partsOf(file: ParcelFileDescriptor) = withContext(decoding) { PhotoParts.of(file, preview) }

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
