package elea.android.ui.photos.text

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset

/** What is selected, of which [from] comes before [to]. */
internal data class Selected(
    val from: TextPlace,
    val to: TextPlace,
)

/** An end of what is selected, or where text begins: how far [along] its [line] it is. */
internal class TextEdge(
    val line: PlacedLine,
    val along: Float,
)

/** The text of a photo and what of it is selected, in the units of its [lines]. */
@Stable
internal class TextSelection(
    val lines: List<PlacedLine>,
    private val letters: Letters,
) {
    var selected: Selected? by mutableStateOf(null)
        private set

    /** Where among the letters a finger is selecting; null while none does. */
    var held: Offset? by mutableStateOf(null)
        private set

    val isHeld: Boolean get() = held != null

    /** The end that stays where it is while a finger moves the other one. */
    var fixed: TextPlace? by mutableStateOf(null)
        private set

    val hasAll: Boolean get() = selected?.let { it.from to it.to } == lines.ends()

    val text: String get() = selected?.let { (from, to) -> lines.textBetween(from, to) }.orEmpty()

    /** Follows a finger to [point]. With a handle it moves one end, and the other one is [fixed]. */
    fun hold(
        point: Offset,
        fixed: TextPlace? = null,
    ) {
        held = lettersAt(point)
        this.fixed = fixed
    }

    fun letGo() {
        held = null
        fixed = null
    }

    /** Where among the letters of the nearest line a finger at [point] is. */
    private fun lettersAt(point: Offset): Offset {
        val line = lines.placeAt(point, letters)?.let { lines[it.line] } ?: return point
        return line.onPhoto(Offset(line.onLine(point).x.coerceIn(0f, line.width), line.height / 2))
    }

    /** Selects from the word at [first] to the one nearest to [point], or that one alone. */
    fun selectWords(
        first: TextPlace,
        point: Offset? = null,
    ) {
        val other = point?.let { lines.placeAt(it, letters) } ?: first
        val (from, to) = listOf(first, other).sorted()
        val end = lines[to.line].words[to.word].text.length
        selected = Selected(from.copy(offset = 0), to.copy(offset = end))
    }

    /** Selects from [fixed] to the letter nearest to [point], whichever comes first; something always stays selected. */
    fun selectTo(
        fixed: TextPlace,
        point: Offset,
    ) {
        val moved = lines.placeAt(point, letters) ?: return
        val (from, to) = listOf(fixed, moved).sorted()
        if (lines.textBetween(from, to).isNotEmpty()) selected = Selected(from, to)
    }

    fun selectAll() {
        selected = lines.ends()?.let { (from, to) -> Selected(from, to) }
    }

    fun clear() {
        selected = null
    }

    /** Where the selection begins and ends. */
    fun edges(): Pair<TextEdge, TextEdge>? = selected?.let { (from, to) -> edge(from) to edge(to) }

    private fun edge(place: TextPlace) = TextEdge(lines[place.line], lines.alongLine(place, letters))

    /** What is selected of the line at [index], from where to where along it; null for nothing. */
    fun spanOf(index: Int): Pair<Float, Float>? {
        val (from, to) = selected ?: return null
        val words = lines[index].words
        if (index !in from.line..to.line || words.isEmpty()) return null
        return (if (index == from.line) lines.alongLine(from, letters) else words.first().left) to
            (if (index == to.line) lines.alongLine(to, letters) else words.last().right)
    }
}
