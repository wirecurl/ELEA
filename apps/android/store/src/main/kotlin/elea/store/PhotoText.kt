package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.Area
import elea.core.PhotoEdit
import elea.core.PhotoSize
import kotlinx.serialization.Serializable

/** A point of a photo, in parts of its width and height. */
@Serializable
public data class Spot(
    val x: Double,
    val y: Double,
)

/** A word, from [start] to [end] along its line in parts of that. */
@Serializable
public data class TextWord(
    val text: String,
    val start: Double,
    val end: Double,
    /** Whether it is one of those that were looked for. */
    val found: Boolean = false,
)

/** A line of text in a photo, with the words of it that show. */
@Serializable
public data class TextLine(
    /** From where the text begins along its upper edge and back along its lower one. */
    val corners: List<Spot>,
    val words: List<TextWord>,
    /** Whether it stands beside the line before, in the same row, such as a price beside its product. */
    val goesOn: Boolean = false,
)

/** A QR code in a photo. */
@Serializable
public data class PhotoCode(
    val text: String,
    /** Around it, from where its upper left is when it stands upright. */
    val corners: List<Spot>,
)

@Serializable
internal class AssetCodes(
    val codes: List<PhotoCode>,
)

@Serializable
internal class AssetText(
    val lines: List<TextLine>,
)

/** An asset to ask the server about the text and the codes of. */
internal class TextOf(
    val id: String,
    /** The edit the phone draws of its file itself; null when it shows what the server has. */
    val drawn: PhotoEdit?,
    /** The size of its file, without which nobody can say where that takes the text. */
    val size: PhotoSize?,
)

/** The asset with this [key] as [Library.text] asks for it; null for what the server knows nothing of. */
internal fun readTextOf(
    connection: SQLiteConnection,
    key: Long,
): TextOf? {
    val id = connection.query("SELECT id FROM assets WHERE key = ?", key) { it.getText(0) }.firstOrNull() ?: return null
    if (readRedrawn(connection, id) == null) return TextOf(id, drawn = null, size = null)
    val edit = readEdit(connection, id)
    val size = if (edit?.isKnown == false) null else readFileSize(connection, id)
    return TextOf(id, edit?.settings ?: PhotoEdit.NONE, size)
}

/**
 * These lines of an untouched photo of this [size] where its [edit] shows them, with the words left of them there, as the
 * server does it for a picture it drew.
 */
internal fun List<TextLine>.shownIn(
    edit: PhotoEdit,
    size: PhotoSize,
): List<TextLine> {
    // Whether a line before in the same row still shows.
    var rowShows = false
    return mapNotNull { line ->
        if (line.corners.size != 4) {
            rowShows = false
            return@mapNotNull null
        }
        val corners = line.corners.map { it.shownIn(edit, size) }
        val words =
            line.words
                .map { if (edit.perspective.isNeutral) it else it.shownIn(edit, size, line.corners, corners) }
                .filter { isWithin(spotAt(corners, (it.start + it.end) / 2)) }
        rowShows = rowShows && line.goesOn
        if (words.isEmpty()) return@mapNotNull null
        TextLine(corners, words, goesOn = rowShows).also { rowShows = true }
    }
}

/** These codes of an untouched photo of this [size] where its [edit] shows them, without those it has cut off. */
@JvmName("codesShownIn")
internal fun List<PhotoCode>.shownIn(
    edit: PhotoEdit,
    size: PhotoSize,
): List<PhotoCode> =
    map { code -> code.copy(corners = code.corners.map { it.shownIn(edit, size) }) }
        .filter { code -> code.corners.isNotEmpty() && isWithin(code.corners.middle) }

private fun Spot.shownIn(
    edit: PhotoEdit,
    size: PhotoSize,
): Spot = edit.placeOf(Area(x, y, 0.0, 0.0), size).let { Spot(it.left, it.top) }

private val List<Spot>.middle: Spot get() = Spot(sumOf { it.x } / size, sumOf { it.y } / size)

/** A word of the line [from] which an [edit] in perspective takes to [to], where what is nearer takes more of it. */
private fun TextWord.shownIn(
    edit: PhotoEdit,
    size: PhotoSize,
    from: List<Spot>,
    to: List<Spot>,
): TextWord {
    val picture = edit.sizeOf(size)

    fun along(at: Double): Double {
        val (first, last, spot) = listOf(spotAt(to, 0.0), spotAt(to, 1.0), spotAt(from, at).shownIn(edit, size))
        val (across, down) = (last.x - first.x) * picture.width to (last.y - first.y) * picture.height
        val length = across * across + down * down
        if (length == 0.0) return at
        val part = across * (spot.x - first.x) * picture.width + down * (spot.y - first.y) * picture.height
        return (part / length).coerceIn(0.0, 1.0)
    }
    return copy(start = along(start), end = along(end))
}

/** The point on the middle of the line between these [corners] that is so far [along] it. */
private fun spotAt(
    corners: List<Spot>,
    along: Double,
): Spot {
    val (start, end, belowEnd, belowStart) = corners

    fun between(axis: (Spot) -> Double): Double {
        val from = (axis(start) + axis(belowStart)) / 2
        val to = (axis(end) + axis(belowEnd)) / 2
        return from + (to - from) * along
    }
    return Spot(between(Spot::x), between(Spot::y))
}

private fun isWithin(spot: Spot) = spot.x in 0.0..1.0 && spot.y in 0.0..1.0
