package elea.android.ui.photos.text

import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import elea.core.ApiException
import elea.store.Asset
import elea.store.PhotoCode
import elea.store.TextLine
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.milliseconds

/** What the text and the codes in a photo depend on. */
internal data class Reading(
    val key: Long,
    /** Tells one picture of the photo from another, such as after an edit. */
    val picture: Any?,
    /** The words to mark. */
    val find: String? = null,
    val isOriginal: Boolean = false,
)

/** What [ask] answered of the text or the codes in the photos looked at last, for as long as the viewer is open. */
@Stable
internal class TextShelf<T>(
    private val ask: suspend (Reading) -> List<T>,
) {
    private var read: Map<Reading, List<T>> by mutableStateOf(emptyMap())

    operator fun get(reading: Reading): List<T>? = read[reading]

    /** What is in the photo with this [key] as it shows unless its original does, as far as it was looked at. */
    fun of(key: Long): List<T> =
        read.entries
            .lastOrNull { (reading) -> reading.key == key && !reading.isOriginal }
            ?.value
            .orEmpty()

    /** Asks for it once the photo was looked at for a moment. What cannot be had now is not there. */
    suspend fun read(reading: Reading) {
        if (reading in read) return
        delay(LOOK)
        val found =
            try {
                ask(reading)
            } catch (_: ApiException) {
                return
            }
        read =
            (read + (reading to found))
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

/** The text and the QR codes in the photos of the viewer. */
internal class TextShelves(
    val lines: TextShelf<TextLine>,
    val codes: TextShelf<PhotoCode>,
)

/** The text and the QR codes in the photo of the viewer. */
internal class PhotoText(
    /** What there is in the picture that shows. */
    val lines: List<TextLine>,
    val codes: List<PhotoCode>,
    /** Whether the photo has any, which it keeps while that of its original has yet to arrive. */
    val hasLines: Boolean,
    val hasCodes: Boolean,
) {
    val exists: Boolean get() = hasLines || hasCodes
}

/**
 * What is written in the [asset] with the words of [find] marked, which is asked for once the photo is [isOpen] and again
 * when the server is back [online]. [showsOriginal] tells that the photo shows as it was taken.
 */
@Composable
internal fun rememberPhotoText(
    shelves: TextShelves,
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
    val reading = Reading(asset.key, picture, isOriginal = showsOriginal && !isUnread)
    val lines = read(shelves.lines, reading.copy(find = find), isOpen, online)
    val codes = read(shelves.codes, reading, isOpen && asset.hasCode, online)
    return PhotoText(
        lines.orEmpty().takeUnless { isUnread }.orEmpty(),
        codes.orEmpty().takeUnless { isUnread }.orEmpty(),
        hasLines = (lines ?: shelves.lines.of(asset.key)).isNotEmpty(),
        hasCodes = (codes ?: shelves.codes.of(asset.key)).isNotEmpty(),
    )
}

/** What [shelf] has for a [reading], for which it asks if that [isWanted]; null as long as it has nothing. */
@Composable
private fun <T> read(
    shelf: TextShelf<T>,
    reading: Reading,
    isWanted: Boolean,
    online: Boolean,
): List<T>? {
    LaunchedEffect(shelf, reading, isWanted, online) { if (isWanted) shelf.read(reading) }
    return shelf[reading]
}
