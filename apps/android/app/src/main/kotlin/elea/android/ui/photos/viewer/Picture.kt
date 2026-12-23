package elea.android.ui.photos.viewer

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.produceState
import androidx.compose.ui.platform.LocalContext
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.decode
import elea.android.ui.photos.decodeWithin
import elea.core.ApiException
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.flow.first

/** A decode without a limit: the server has limited the size already. */
private const val WHOLE = Int.MAX_VALUE

/** Android draws no bitmap beyond 100 MB. A photo of 24 megapixels still fits whole. */
private const val MOST_BYTES = 100_000_000

/** Enough for a preview that fills the screen of a phone. */
private const val PREVIEW_BYTES = 16_000_000

/** An image of an asset, or why there is none yet. */
internal data class Picture(
    val image: Bitmap? = null,
    /** Neither the phone nor the server has one to show. */
    val isMissing: Boolean = false,
)

/**
 * The preview of an asset, with the thumbnail in its place as long as only that is there. The phone's own file comes
 * before what only the server has.
 */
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
                library.image(key, Rendition.PREVIEW, fetch = false)?.let { decode(it, WHOLE) }
                    ?: PhoneImages(context, library.phone).picture(key, PREVIEW_BYTES)
                    ?: library.image(key, Rendition.PREVIEW)?.let { decode(it, WHOLE) }
            } catch (_: ApiException) {
                null
            }
        value = if (preview != null) Picture(preview) else Picture(value.image, isMissing = value.image == null)
    }
}

/**
 * The file the asset shows, for more detail than its preview has, once [wanted]; null if the phone cannot decode it.
 */
@Composable
internal fun rememberOriginal(
    library: Library,
    key: Long,
    wanted: Boolean,
): State<Bitmap?> {
    val context = LocalContext.current.applicationContext
    return produceState(null, library, key, wanted) {
        // Stays once it is there, so that zooming in and out does not load it again.
        if (!wanted || value != null) return@produceState
        value = PhoneImages(context, library.phone).picture(key, MOST_BYTES)
        if (value != null) return@produceState
        val shown = library.asset(key).first()?.shown ?: return@produceState
        val type = shown.mimeType
        if (shown.isRaw || type == null || !ImageDecoder.isMimeTypeSupported(type)) return@produceState
        value =
            try {
                library.image(key, Rendition.ORIGINAL)?.let { decodeWithin(ImageDecoder.createSource(it), MOST_BYTES) }
            } catch (_: ApiException) {
                null
            }
    }
}
