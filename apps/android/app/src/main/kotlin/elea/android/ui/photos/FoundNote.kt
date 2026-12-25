package elea.android.ui.photos

import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import elea.store.FoundIn
import elea.store.FoundPart
import elea.store.FoundRow

/** By which text a photo was found, with the words found standing out. */
internal class FoundNote(
    private val source: String,
    private val parts: List<FoundPart>,
) {
    val text: String = source + parts.joinToString("") { it.text }

    /**
     * Where the text is from, what stands before the first words found, these, and what follows, in which others have
     * the style [marked].
     */
    fun parts(marked: SpanStyle): List<AnnotatedString> {
        val first = parts.indexOfFirst { it.found }.let { if (it < 0) parts.size else it }
        val split = listOf(parts.take(first), parts.drop(first).take(1), parts.drop(first + 1))
        return listOf(AnnotatedString(source)) +
            split.map { some ->
                buildAnnotatedString {
                    for (part in some) if (part.found) withStyle(marked) { append(part.text) } else append(part.text)
                }
            }
    }
}

/** What [rows] say in one line, in which the [name] of a source stands before its first row only. */
internal fun foundNote(
    rows: List<FoundRow>,
    name: (FoundIn) -> String,
): FoundNote =
    FoundNote(
        rows.firstOrNull()?.let { name(it.source) }.orEmpty(),
        rows.flatMapIndexed { index, row ->
            val before = rows.getOrNull(index - 1) ?: return@flatMapIndexed row.parts
            val source = if (before.source == row.source) "" else name(row.source)
            listOf(FoundPart(" · $source", found = false)) + row.parts
        },
    )
