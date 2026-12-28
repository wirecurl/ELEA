package elea.android.ui.photos.viewer

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.produceState
import androidx.compose.ui.platform.LocalContext
import elea.android.R
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.WHOLE
import elea.android.ui.photos.decode
import elea.android.ui.photos.decodeWithin
import elea.android.ui.photos.previewOf
import elea.core.ApiException
import elea.store.Library
import elea.store.Rendition
import elea.store.Resource
import kotlinx.coroutines.flow.first
import java.io.File
import kotlin.math.max

/** Android draws no bitmap beyond 100 MB. A photo of 24 megapixels still fits whole. */
internal const val MOST_BYTES = 100_000_000

/** An image of an asset, or why there is none yet. */
internal data class Picture(
    val image: Bitmap? = null,
    /** Neither the phone nor the server has one to show. */
    val isMissing: Boolean = false,
)

/** The preview of an asset, with the thumbnail in its place as long as only that is there. */
@Composable
internal fun rememberPreview(
    library: Library,
    key: Long,
    version: Int,
    online: Boolean,
): State<Picture> {
    val context = LocalContext.current.applicationContext
    // An image outlasts a new version until that has arrived.
    return produceState(Picture(), library, key, version, online) {
        if (value.image == null) {
            library.image(key, Rendition.THUMBNAIL, fetch = false)?.let { value = Picture(decode(it, WHOLE)) }
        }
        val preview =
            try {
                previewOf(library, PhoneImages(context, library.phone), key)
            } catch (_: ApiException) {
                null
            }
        // Without the server an edit made on the phone may be there as a thumbnail only.
        val image = preview ?: library.image(key, Rendition.THUMBNAIL, fetch = false)?.let { decode(it, WHOLE) }
        value = Picture(image ?: value.image, isMissing = image == null && value.image == null)
    }
}

/** The photo with all its pixels, and what there is to say while it is not there. */
internal data class FullSize(
    val image: Bitmap? = null,
    val note: Note? = null,
) {
    enum class Note(
        @StringRes val text: Int,
    ) {
        LOADING(R.string.viewer_full_loading),

        /** Only the server has it, which is out of reach. */
        OFFLINE(R.string.viewer_full_offline),
        FAILED(R.string.viewer_full_failed),
    }
}

/** From this side on a photo has more to show than its preview. */
private const val PREVIEW_SIDE = 2048

/**
 * What the asset shows with more detail than its preview has, once [wanted]: its file, or what the server makes of one that
 * the phone cannot read, such as most RAWs. There is none of an edit that the server has yet to draw.
 */
@Composable
internal fun rememberFullSize(
    library: Library,
    key: Long,
    wanted: Boolean,
    online: Boolean,
): State<FullSize> {
    val context = LocalContext.current.applicationContext
    return produceState(FullSize(), library, key, wanted, online) {
        // Stays once it is there, so that zooming in and out does not load it again.
        if (!wanted || value.image != null) return@produceState
        val asset = library.asset(key).first()
        val shown = asset?.shown?.takeUnless { asset.isRedrawn }
        val own = PhoneImages(context, library.phone).picture(key, MOST_BYTES)
        // Of some RAWs a phone reads no more than the small picture in them.
        val isFull = own != null && (shown?.isRaw != true || max(own.width, own.height) > PREVIEW_SIDE)
        value = if (isFull || shown == null) FullSize(own) else fullSizeOf(library, key, shown) { value = it }
    }
}

private suspend fun fullSizeOf(
    library: Library,
    key: Long,
    shown: Resource,
    onLoad: (FullSize) -> Unit,
): FullSize {
    val type = shown.mimeType
    val isReadable = !shown.isRaw && type != null && ImageDecoder.isMimeTypeSupported(type)
    return try {
        val own = if (isReadable) library.image(key, Rendition.ORIGINAL)?.let { wholeOf(it) } else null
        if (own != null) return FullSize(own)
        // The server may still have to make it, which takes a while.
        onLoad(FullSize(note = FullSize.Note.LOADING))
        library.fullSize(key)?.let { wholeOf(it) }?.let { FullSize(it) } ?: FullSize(note = FullSize.Note.FAILED)
    } catch (e: ApiException) {
        FullSize(note = if (e is ApiException.Unreachable) FullSize.Note.OFFLINE else FullSize.Note.FAILED)
    }
}

/** All of a [file] as large as Android draws one; null if this phone cannot read it. */
internal suspend fun wholeOf(file: File): Bitmap? = decodeWithin(ImageDecoder.createSource(file), MOST_BYTES)
