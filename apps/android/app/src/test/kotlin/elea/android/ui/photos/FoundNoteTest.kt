package elea.android.ui.photos

import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import elea.store.FoundIn
import elea.store.FoundPart
import elea.store.FoundRow
import org.junit.Assert.assertEquals
import org.junit.Test

class FoundNoteTest {
    private val marked = SpanStyle(fontWeight = FontWeight.Bold)

    /** A row in which the words in brackets were found. */
    private fun row(
        source: FoundIn,
        text: String,
    ) = FoundRow(
        source,
        text
            .split('[', ']')
            .mapIndexed {
                index,
                part,
                ->
                FoundPart(part, index % 2 == 1)
            }.filter { it.text.isNotEmpty() },
    )

    private fun note(vararg rows: FoundRow) = foundNote(rows.toList()) { "${it.name.lowercase()}: " }

    @Test
    fun `names the source of a row once`() {
        val note =
            note(
                row(FoundIn.PHOTO, "FRISCHE [MILCH] 1,09"),
                row(FoundIn.PHOTO, "[MILCH]REIS"),
                row(FoundIn.FILE_NAME, "[milch].jpg"),
            )
        assertEquals("photo: FRISCHE MILCH 1,09 · MILCHREIS · file_name: milch.jpg", note.text)
    }

    @Test
    fun `sets off the first words found, and marks those after them`() {
        val (source, before, first, after) =
            note(row(FoundIn.PHOTO, "FRISCHE [MILCH] und [MILCH]REIS")).parts(marked)
        assertEquals(
            listOf("photo: ", "FRISCHE ", "MILCH", " und MILCHREIS"),
            listOf(source, before, first, after).map { it.text },
        )
        assertEquals(emptyList<Any>(), before.spanStyles)
        assertEquals(listOf(0 to 5), first.spanStyles.map { it.start to it.end })
        assertEquals(listOf(5 to 10), after.spanStyles.map { it.start to it.end })
    }

    @Test
    fun `a row without words found is only text`() {
        val parts = note(row(FoundIn.CAMERA, "Canon EOS")).parts(marked)
        assertEquals(listOf("camera: ", "Canon EOS", "", ""), parts.map { it.text })
    }
}
