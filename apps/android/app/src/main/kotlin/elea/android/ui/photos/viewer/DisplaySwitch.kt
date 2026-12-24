package elea.android.ui.photos.viewer

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.components.IconAction
import elea.store.Asset
import elea.store.Change
import java.util.Locale

/** Switches a RAW pair between its RAW and the photo the camera made of it. */
@Composable
internal fun DisplaySwitch(
    asset: Asset,
    onChange: (Change, Int) -> Unit,
) {
    if (asset.showsRaw) {
        val format = formatOf(asset.processed?.mimeType)
        val label =
            if (format == null) {
                stringResource(R.string.viewer_show_processed)
            } else {
                stringResource(R.string.viewer_show_format, format)
            }
        IconAction(R.drawable.lucide_image, label) {
            onChange(Change.SHOW_PROCESSED, R.string.viewer_showing_processed)
        }
    } else {
        IconAction(R.drawable.lucide_aperture, stringResource(R.string.viewer_show_raw)) {
            onChange(Change.SHOW_RAW, R.string.viewer_showing_raw)
        }
    }
}

/** The format of a photo as people know it, such as JPEG or HEIC; null if its [mimeType] is unknown. */
internal fun formatOf(mimeType: String?): String? =
    when (val subtype = mimeType?.substringAfter('/', "")?.uppercase(Locale.ROOT)) {
        null, "" -> null
        "HEIF" -> "HEIC"
        else -> subtype
    }
