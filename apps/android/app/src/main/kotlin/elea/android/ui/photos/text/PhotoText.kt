package elea.android.ui.photos.text

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import elea.core.ApiException
import elea.store.Asset
import elea.store.TextLine
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.milliseconds

/** What the text in a photo depends on. */
internal data class Reading(
    val key: Long,
    /** Tells one picture of the photo from another, such as after an edit. */
    val picture: Any?,
    /** The words to mark. */
    val find: String?,
    val isOriginal: Boolean = false,
)

/** What [ask] answered of the text in the photos looked at last, for as long as the viewer is open. */
@Stable
internal class TextShelf(
    private val ask: suspend (Reading) -> List<TextLine>,
) {
    private var read: Map<Reading, List<TextLine>> by mutableStateOf(emptyMap())

    operator fun get(reading: Reading): List<TextLine>? = read[reading]

    /** The text in the photo with this [key] as it shows unless its original does, as far as it was looked at. */
    fun of(key: Long): List<TextLine> =
        read.entries
            .lastOrNull { (reading) -> reading.key == key && !reading.isOriginal }
            ?.value
            .orEmpty()

    /** Asks for the text once the photo was looked at for a moment. What cannot be had now is not there. */
    suspend fun read(reading: Reading) {
        if (reading in read) return
        delay(LOOK)
        val lines =
            try {
                ask(reading)
            } catch (_: ApiException) {
                return
            }
        read =
            (read + (reading to lines))
                .entries
                .toList()
                .takeLast(KEPT)
                .associate { it.toPair() }
    }

    internal companion object {
        /** So long that nothing is asked about photos swiped past. */
        val LOOK = 250.milliseconds
        const val KEPT = 12
    }
}

/** The text in the photo of the viewer. */
internal class PhotoText(
    /** What there is in the picture that shows. */
    val lines: List<TextLine>,
    /** Whether the photo has any, which it keeps while that of its original has yet to arrive. */
    val exists: Boolean,
)

/**
 * The text in the [asset] with the words of [find] marked, which is asked for once the photo is [isOpen] and again when
 * the server is back [online]. [showsOriginal] tells that the photo shows as it was taken.
 */
@Composable
internal fun rememberPhotoText(
    shelf: TextShelf,
    asset: Asset?,
    find: String?,
    isOpen: Boolean,
    online: Boolean,
    showsOriginal: Boolean,
): PhotoText? {
    if (asset == null || asset.isVideo) return null
    // Edited on a phone, it was taken in another file, in which nobody read the text.
    val isUnread = showsOriginal && asset.original?.id != asset.file.id
    val picture = listOf(asset.shown.id, asset.geometry, asset.edit?.settings, asset.isRedrawn)
    val reading = Reading(asset.key, picture, find, isOriginal = showsOriginal && !isUnread)
    LaunchedEffect(shelf, reading, isOpen, online) { if (isOpen) shelf.read(reading) }
    val lines = shelf[reading]
    return PhotoText(
        lines.orEmpty().takeUnless { isUnread }.orEmpty(),
        exists = (lines ?: shelf.of(asset.key)).isNotEmpty(),
    )
}
