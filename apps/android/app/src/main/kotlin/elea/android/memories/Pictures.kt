package elea.android.memories

import android.content.Context
import android.graphics.Bitmap
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.decode
import elea.core.ApiException
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.withTimeoutOrNull
import java.io.File
import kotlin.time.Duration.Companion.seconds

/**
 * A picture of the entry of the [library] with this [key] for another app to draw, at least [pixels] wide and high if
 * there is one so large: of the phone, or from the server if that answers soon. Null when neither has one.
 */
internal suspend fun pictureOf(
    context: Context,
    library: Library,
    key: Long,
    pixels: Int,
): Bitmap? {
    suspend fun File.decoded() = decode(this, pixels)

    val picture =
        library.image(key, Rendition.PREVIEW, fetch = false)?.decoded()
            ?: PhoneImages(context, library.phone).thumbnail(key, pixels)
            ?: withTimeoutOrNull(LONGEST_FETCH) { library.fetched(key) }?.decoded()
            ?: library.image(key, Rendition.THUMBNAIL, fetch = false)?.decoded()
    // Only the app itself can draw what lies in the memory of the graphics chip.
    return if (picture?.config == Bitmap.Config.HARDWARE) picture.copy(Bitmap.Config.ARGB_8888, false) else picture
}

private suspend fun Library.fetched(key: Long): File? =
    try {
        image(key, Rendition.PREVIEW)
    } catch (_: ApiException) {
        null
    }

private val LONGEST_FETCH = 5.seconds
