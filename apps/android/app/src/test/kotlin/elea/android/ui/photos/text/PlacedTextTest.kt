package elea.android.ui.photos.text

import androidx.compose.ui.geometry.Offset
import elea.store.PhotoCode
import elea.store.Spot
import elea.store.TextLine
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import kotlin.math.cos
import kotlin.math.sin

/** In a photo twice as wide as high. */
class PlacedTextTest {
    private val upright = textLine("Milch 1,09")
    private val headFirst = upright.moved { (x, y) -> Spot(1 - x, 1 - y) }
    private val mirrored = upright.moved { (x, y) -> Spot(1 - x, y) }

    private fun place(
        lines: List<TextLine>,
        x: Double,
        y: Double,
    ) = lines.placedOn(2f).placeAt(at(x, y), TensWide)

    private fun assertNear(
        expected: Offset,
        actual: Offset,
    ) = assertEquals("$expected, not $actual", 0f, (expected - actual).getDistance(), 1e-5f)

    @Test
    fun `lays a line out along its text, with its words where they are`() {
        val line = listOf(upright).placedOn(2f).single()
        assertNear(Offset(0.1f, 0.05f), line.start)
        assertNear(Offset(1f, 0f), line.along)
        assertNear(Offset(0f, 1f), line.down)
        assertEquals(0.5f, line.width, 1e-5f)
        assertEquals(0.025f, line.height, 1e-5f)
        assertEquals(listOf("Milch", "1,09"), line.words.map { it.text })
        assertEquals(listOf(0f, 0.3f), line.words.map { it.left })
        assertEquals(listOf(0.25f, 0.5f), line.words.map { it.right })
    }

    @Test
    fun `turns and mirrors a line as the photo is`() {
        val quarter = upright.moved { (x, y) -> Spot(1 - y, x) }
        val turned = listOf(quarter).placedOn(1f).single()
        assertNear(Offset(0f, 1f), turned.along)
        assertNear(Offset(-1f, 0f), turned.down)
        val other = listOf(mirrored).placedOn(2f).single()
        assertNear(Offset(-1f, 0f), other.along)
        assertNear(Offset(0f, 1f), other.down)
    }

    @Test
    fun `a point goes to a slanted line and back`() {
        val angle = Math.toRadians(20.0)
        val slanted =
            upright.moved { (x, y) -> Spot(x * cos(angle) - y * sin(angle) + 0.2, x * sin(angle) + y * cos(angle)) }
        val line =
            listOf(slanted, slanted.copy(corners = slanted.corners.mapIndexed { at, (x, y) -> Spot(x + at / 50.0, y) }))
        line.placedOn(1f).forEach {
            assertNear(Offset(0.3f, 0.02f), it.onLine(it.onPhoto(Offset(0.3f, 0.02f))))
            assertNear(it.start, it.onPhoto(Offset.Zero))
        }
    }

    @Test
    fun `a line without an area or without its corners is left out`() {
        val flat = upright.moved { (x) -> Spot(x, 0.1) }
        val broken = upright.copy(corners = upright.corners.take(2))
        assertEquals(emptyList<PlacedLine>(), listOf(flat, broken).placedOn(2f))
    }

    @Test
    fun `the nearest place is a boundary between two letters`() {
        // “Milch” reaches from 0.1 to 0.35, so a letter is 0.05 wide.
        assertEquals(TextPlace(0, 0, 0), place(listOf(upright), 0.1, 0.12))
        assertEquals(TextPlace(0, 0, 1), place(listOf(upright), 0.16, 0.12))
        assertEquals(TextPlace(0, 0, 2), place(listOf(upright), 0.18, 0.12))
    }

    @Test
    fun `in a gap it goes to the nearer word, and beyond the ends to those`() {
        assertEquals(TextPlace(0, 0, 5), place(listOf(upright), 0.36, 0.12))
        assertEquals(TextPlace(0, 1, 0), place(listOf(upright), 0.39, 0.12))
        assertEquals(TextPlace(0, 1, 4), place(listOf(upright), 0.9, 0.12))
        assertEquals(TextPlace(0, 0, 0), place(listOf(upright), 0.0, 0.0))
    }

    @Test
    fun `it is in the nearest line that has words`() {
        val below = textLine("Brot", top = 0.3)
        val wordless = textLine("x", top = 0.17).copy(words = emptyList())
        assertEquals(0, place(listOf(upright, wordless, below), 0.12, 0.17)?.line)
        assertEquals(2, place(listOf(upright, wordless, below), 0.12, 0.28)?.line)
        assertNull(place(listOf(wordless), 0.5, 0.5))
        assertNull(place(emptyList(), 0.5, 0.5))
    }

    @Test
    fun `it follows a line that stands on its head or is mirrored`() {
        assertEquals(TextPlace(0, 0, 1), place(listOf(headFirst), 0.84, 0.88))
        assertEquals(TextPlace(0, 0, 1), place(listOf(mirrored), 0.84, 0.12))
    }

    @Test
    fun `it never parts a letter from its accent or half of an emoji from the other`() {
        // The second character of each pair takes no room of its own.
        val pairs = Letters { text -> FloatArray(text.length) { (it / 2 + 1) * 10f } }
        val line = listOf(textLine("ééé", left = 0.0, width = 0.6)).placedOn(2f)
        val offsets = (0..60).map { line.placeAt(at(it / 100.0, 0.12), pairs)?.offset }
        assertEquals(listOf(0, 2, 4, 6), offsets.distinct())
    }

    @Test
    fun `a place is as far along its line as its letters reach`() {
        val lines = listOf(upright).placedOn(2f)
        assertEquals(0f, lines.alongLine(TextPlace(0, 0, 0), TensWide), 1e-5f)
        assertEquals(0.1f, lines.alongLine(TextPlace(0, 0, 2), TensWide), 1e-5f)
        assertEquals(0.5f, lines.alongLine(TextPlace(0, 1, 4), TensWide), 1e-5f)
        assertEquals(
            "letters nobody can measure",
            0.3f,
            lines.alongLine(TextPlace(0, 1, 4)) { FloatArray(it.length) },
            1e-5f,
        )
    }

    @Test
    fun `a finger means the word it is on or close to`() {
        val lines = listOf(upright, textLine("Brot", top = 0.2)).placedOn(2f)
        assertEquals(TextPlace(0, 1, 0), lines.wordAt(at(0.45, 0.12), 0f))
        assertNull("between two words", lines.wordAt(at(0.375, 0.12), 0.01f))
        assertEquals(TextPlace(0, 0, 0), lines.wordAt(at(0.36, 0.12), 0.02f))
        assertEquals(TextPlace(1, 0, 0), lines.wordAt(at(0.2, 0.19), 0.01f))
        assertNull(lines.wordAt(at(0.2, 0.6), 0.01f))
    }

    @Test
    fun `a finger on any word of a link means that`() {
        val lines = listOf(textLine("Tel. 0761 / 12345 oder", width = 0.8)).placedOn(2f)
        val number = TextLink(1..3, "tel:076112345")
        val middles = lines.single().words.map { lines.linkAt(Offset(0.1f + it.left + it.width / 2, 0.06f), 0f) }
        assertEquals(listOf(null, number, number, number, null), middles)
    }

    @Test
    fun `a finger means the code it is on or beside`() {
        fun code(
            text: String,
            left: Double,
            width: Double = 0.1,
        ) = PhotoCode(text, textLine("x", left, top = 0.4, width, height = 0.2).corners)

        val turned = textLine("x", 0.7, 0.4, 0.1, 0.2).moved { (x, y) -> Spot(1.5 - x, 1 - y) }
        val codes =
            listOf(code("left", 0.1), code("right", 0.3), PhotoCode("turned", turned.corners), code("none", 0.5, 0.0))
                .placedOn(2f)
        assertEquals("one without an area is left out", listOf("left", "right", "turned"), codes.map { it.text })
        assertEquals("left", codes.codeAt(at(0.15, 0.5), 0f)?.text)
        assertEquals("turned", codes.codeAt(at(0.75, 0.5), 0f)?.text)
        assertEquals("the nearer one", "right", codes.codeAt(at(0.27, 0.5), 0.1f)?.text)
        assertNull(codes.codeAt(at(0.25, 0.5), 0.01f))
        assertNull("a code cannot stand for text", codes.map(PlacedCode::area).wordAt(at(0.15, 0.5), 0f))
    }

    @Test
    fun `the text has a line for each row, also of one whose parts stand apart`() {
        val lines =
            listOf(
                textLine("REWE Markt"),
                textLine("Milch"),
                textLine("1,09 B", goesOn = true),
                textLine("Summe 1,09"),
            ).placedOn(2f)
        assertEquals("REWE Markt\nMilch 1,09 B\nSumme 1,09", lines.wholeText())
        assertEquals(listOf(0..0, 1..2, 3..3), lines.rows())
        assertEquals("", emptyList<PlacedLine>().wholeText())
        assertEquals("", listOf(textLine("x").copy(words = emptyList())).placedOn(2f).wholeText())
    }

    @Test
    fun `a part of the text begins and ends within its words`() {
        val lines = listOf(textLine("Milch 1,09"), textLine("Brot"), textLine("2,50", goesOn = true)).placedOn(2f)
        assertEquals("ch 1,09\nBrot 2,", lines.textBetween(TextPlace(0, 0, 3), TextPlace(2, 0, 2)))
        assertEquals("il", lines.textBetween(TextPlace(0, 0, 1), TextPlace(0, 0, 3)))
        assertEquals("1,09\nBrot", lines.textBetween(TextPlace(0, 0, 5), TextPlace(2, 0, 0)))
        assertEquals("", lines.textBetween(TextPlace(0, 0, 5), TextPlace(0, 1, 0)))
    }
}
