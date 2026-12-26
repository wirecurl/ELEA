package elea.android.ui.photos.text

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import elea.store.PhotoCode
import elea.store.TextLine
import kotlin.math.hypot

/** A word in its line, in parts of the width of the photo along the line. */
internal data class PlacedWord(
    val text: String,
    val isFound: Boolean,
    val left: Float,
    val width: Float,
) {
    val right: Float get() = left + width
}

/**
 * A line of text as it lies on the photo, turned, slanted or mirrored: it begins at [start] and goes on in the direction
 * [along], and [down] is where the feet of its letters are. All of it is in parts of the width of the photo.
 */
internal class PlacedLine(
    val start: Offset,
    val along: Offset,
    val down: Offset,
    val width: Float,
    val height: Float,
    val words: List<PlacedWord>,
    val links: List<TextLink>,
    /** Whether it goes on in the row of the line before. */
    val goesOn: Boolean,
) {
    /** What of the photo it covers. */
    val bounds: Rect = boundsOf(0f, width)

    /** [point] of the photo as the line sees it: along it and down from its upper edge. */
    fun onLine(point: Offset): Offset {
        val (x, y) = point - start
        val determinant = along.x * down.y - along.y * down.x
        if (determinant == 0f) return Offset.Zero
        return Offset((down.y * x - down.x * y) / determinant, (along.x * y - along.y * x) / determinant)
    }

    /** The opposite of [onLine]. */
    fun onPhoto(point: Offset): Offset = start + along * point.x + down * point.y

    /** What of the photo it covers between two places along it. */
    fun boundsOf(
        from: Float,
        to: Float,
    ): Rect {
        val corners = listOf(from, to).flatMap { x -> listOf(0f, height).map { onPhoto(Offset(x, it)) } }
        return Rect(corners.minOf { it.x }, corners.minOf { it.y }, corners.maxOf { it.x }, corners.maxOf { it.y })
    }

    fun textOf(words: IntRange): String = this.words.slice(words).joinToString(" ") { it.text }
}

/** A place in the text: before the character [offset] of a word. */
internal data class TextPlace(
    val line: Int,
    val word: Int,
    val offset: Int,
) : Comparable<TextPlace> {
    override fun compareTo(other: TextPlace): Int =
        compareValuesBy(this, other, { it.line }, { it.word }, { it.offset })
}

/** Tells how far each character of a text reaches, in any unit; one that is only part of a letter as far as that. */
internal fun interface Letters {
    fun reaches(text: String): FloatArray
}

/** Lays the lines out over a photo of this [aspect]; one without an area, as a broken answer has it, is left out. */
internal fun List<TextLine>.placedOn(aspect: Float): List<PlacedLine> =
    mapNotNull { line ->
        val corners = line.corners.map { (x, y) -> Offset(x.toFloat(), y.toFloat() / aspect) }
        if (corners.size != 4) return@mapNotNull null
        val (start, end, _, below) = corners
        val (along, down) = end - start to below - start
        val (width, height) = hypot(along.x, along.y) to hypot(down.x, down.y)
        if (!(width > 0 && height > 0)) return@mapNotNull null
        PlacedLine(
            start,
            along / width,
            down / height,
            width,
            height,
            line.words.map { word ->
                val left = word.start.toFloat() * width
                PlacedWord(word.text, word.found, left, (word.end.toFloat() * width - left).coerceAtLeast(0f))
            },
            linksIn(line.words.map { it.text }),
            line.goesOn,
        )
    }

/** A QR code as it lies on the photo. */
internal class PlacedCode(
    val text: String,
    val area: PlacedLine,
)

/** Lays the codes out as [placedOn] does lines, which lie on a photo in the same way. */
@JvmName("codesPlacedOn")
internal fun List<PhotoCode>.placedOn(aspect: Float): List<PlacedCode> =
    flatMap { code ->
        listOf(TextLine(code.corners, words = emptyList())).placedOn(aspect).map { PlacedCode(code.text, it) }
    }

/** The code at [point] of the photo or closer to it than [slack]. */
internal fun List<PlacedCode>.codeAt(
    point: Offset,
    slack: Float,
): PlacedCode? = filter { it.area.distanceTo(point) <= slack }.minByOrNull { it.area.distanceTo(point) }

private fun outside(
    value: Float,
    length: Float,
) = maxOf(-value, value - length, 0f)

/** How far [point] of the photo is from this line. */
private fun PlacedLine.distanceTo(point: Offset): Float {
    val (x, y) = onLine(point)
    return hypot(outside(x, width), outside(y, height))
}

/** The character nearest to [point] of the photo, so that a selection goes on where the finger leaves the text. */
internal fun List<PlacedLine>.placeAt(
    point: Offset,
    letters: Letters,
): TextPlace? {
    val index = indices.filter { this[it].words.isNotEmpty() }.minByOrNull { this[it].distanceTo(point) } ?: return null
    val words = this[index].words
    val x = this[index].onLine(point).x
    // A crop may have cut away the words between two; from the middle of the gap on, the next one is nearer.
    val word =
        (0 until words.lastIndex).firstOrNull { x < (words[it].right + words[it + 1].left) / 2 } ?: words.lastIndex
    return TextPlace(index, word, words[word].offsetAt(x, letters))
}

/** The boundary between two letters nearest to [x] along the line. */
private fun PlacedWord.offsetAt(
    x: Float,
    letters: Letters,
): Int {
    val reaches = letters.reaches(text)
    val total = reaches.lastOrNull() ?: return 0
    val at = if (width > 0) (x - left) / width * total else 0f
    var offset = reaches.indices.count { (reaches[it] + (reaches.getOrNull(it - 1) ?: 0f)) / 2 <= at }
    // Accents and the like take no room of their own, and are not to be left behind.
    while (offset in 1..reaches.lastIndex && reaches[offset] == reaches[offset - 1]) offset += 1
    return offset
}

/** How far along its line the [place] is. */
internal fun List<PlacedLine>.alongLine(
    place: TextPlace,
    letters: Letters,
): Float {
    val word = this[place.line].words[place.word]
    val reaches = letters.reaches(word.text)
    val total = reaches.lastOrNull() ?: 0f
    if (place.offset == 0 || total == 0f) return word.left
    return word.left + word.width * reaches[place.offset - 1] / total
}

/** The beginning of the word a finger is on at [point] of the photo, or closer to than [slack]; null beside the text. */
internal fun List<PlacedLine>.wordAt(
    point: Offset,
    slack: Float,
): TextPlace? {
    val near = indices.filter { this[it].distanceTo(point) <= slack }.sortedBy { this[it].distanceTo(point) }
    return near.firstNotNullOfOrNull { index ->
        val x = this[index].onLine(point).x
        val words = this[index].words
        val word = words.indices.minByOrNull { maxOf(words[it].left - x, x - words[it].right) }
        word?.takeIf { x in words[it].left - slack..words[it].right + slack }?.let { TextPlace(index, it, 0) }
    }
}

/** The link at [point] of the photo or closer to it than [slack]. */
internal fun List<PlacedLine>.linkAt(
    point: Offset,
    slack: Float,
): TextLink? = wordAt(point, slack)?.let { place -> this[place.line].links.firstOrNull { place.word in it.words } }

/** What stands between a word and the one before it. */
private fun List<PlacedLine>.separatorBefore(
    line: Int,
    word: Int,
) = when {
    word > 0 || this[line].goesOn -> " "
    else -> "\n"
}

/** The text between two places, with a line for each row of the photo. */
internal fun List<PlacedLine>.textBetween(
    from: TextPlace,
    to: TextPlace,
): String =
    buildString {
        for (line in from.line..to.line) {
            for ((index, word) in this@textBetween[line].words.withIndex()) {
                val place = TextPlace(line, index, 0)
                val end = place.copy(offset = word.text.length)
                if (end < from || place > to) continue
                if (isNotEmpty()) append(separatorBefore(line, index))
                val first = if (from > place) from.offset else 0
                append(word.text, first, if (to < end) to.offset else word.text.length)
            }
        }
    }.trim()

/** All of the text. */
internal fun List<PlacedLine>.wholeText(): String {
    val (from, to) = ends() ?: return ""
    return textBetween(from, to)
}

/** Where the text begins and ends; null without any. */
internal fun List<PlacedLine>.ends(): Pair<TextPlace, TextPlace>? {
    val first = indexOfFirst { it.words.isNotEmpty() }
    if (first < 0) return null
    val last = indexOfLast { it.words.isNotEmpty() }
    val words = this[last].words
    return TextPlace(first, 0, 0) to TextPlace(last, words.lastIndex, words.last().text.length)
}

/** The lines of each row of the photo, such as a product and its price. */
internal fun List<PlacedLine>.rows(): List<IntRange> {
    val starts = indices.filter { it == 0 || !this[it].goesOn }
    return starts.mapIndexed { index, start -> start until (starts.getOrNull(index + 1) ?: size) }
}
