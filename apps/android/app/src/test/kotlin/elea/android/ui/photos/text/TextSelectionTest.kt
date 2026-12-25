package elea.android.ui.photos.text

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class TextSelectionTest {
    // A letter is 0.05 wide, and the lines begin at 0.1.
    private val lines = listOf(textLine("Milch 1,09"), textLine("Brot", top = 0.3, width = 0.2)).placedOn(2f)
    private val selection = TextSelection(lines, TensWide)

    private fun edges() = selection.edges()?.let { (from, to) -> from.along to to.along }

    @Test
    fun `holding a word selects it, and moving on the words up to there`() {
        selection.selectWords(TextPlace(0, 1, 0))
        assertEquals("1,09", selection.text)
        selection.selectWords(TextPlace(0, 1, 0), at(0.16, 0.12))
        assertEquals("backwards", "Milch 1,09", selection.text)
        selection.selectWords(TextPlace(0, 1, 0), at(0.16, 0.32))
        assertEquals("1,09\nBrot", selection.text)
        selection.selectWords(TextPlace(0, 1, 0), at(0.45, 0.12))
        assertEquals("1,09", selection.text)
    }

    @Test
    fun `a handle goes from letter to letter, also past the other one`() {
        selection.selectWords(TextPlace(0, 0, 0))
        val fixed = checkNotNull(selection.selected).from
        selection.selectTo(fixed, at(0.2, 0.12))
        assertEquals("Mi", selection.text)
        selection.selectTo(TextPlace(0, 0, 3), at(0.15, 0.12))
        assertEquals("il", selection.text)
        selection.selectTo(TextPlace(0, 0, 3), at(0.3, 0.12))
        assertEquals("c", selection.text)
        selection.selectTo(TextPlace(0, 0, 3), at(0.2, 0.33))
        assertEquals("ch 1,09\nBr", selection.text)
    }

    @Test
    fun `something always stays selected under a handle`() {
        selection.selectWords(TextPlace(0, 0, 0))
        selection.selectTo(TextPlace(0, 0, 2), at(0.25, 0.12))
        assertEquals("l", selection.text)
        selection.selectTo(TextPlace(0, 0, 2), at(0.2, 0.12))
        assertEquals("l", selection.text)
        selection.selectWords(TextPlace(0, 0, 0))
        selection.selectTo(TextPlace(0, 0, 5), at(0.4, 0.12))
        assertEquals("not the space alone", "Milch", selection.text)
    }

    @Test
    fun `all of it can be selected, and nothing`() {
        selection.selectAll()
        assertEquals("Milch 1,09\nBrot", selection.text)
        assertTrue(selection.hasAll)
        selection.selectWords(TextPlace(1, 0, 0))
        assertFalse(selection.hasAll)
        selection.clear()
        assertEquals("", selection.text)
        assertNull(selection.edges())
        assertFalse(selection.hasAll)

        val empty = TextSelection(emptyList(), TensWide)
        empty.selectAll()
        assertNull(empty.selected)
    }

    @Test
    fun `each line shows what of it is selected`() {
        selection.selectWords(TextPlace(0, 0, 0))
        selection.selectTo(TextPlace(0, 0, 2), at(0.2, 0.33))
        assertEquals(0.1f to 0.5f, selection.spanOf(0))
        assertEquals(0f, selection.spanOf(1)?.first)
        assertEquals(0.1f, selection.spanOf(1)?.second ?: 0f, 1e-5f)
        assertEquals(0.1f, edges()?.first)
        selection.selectWords(TextPlace(1, 0, 0))
        assertNull(selection.spanOf(0))
    }

    @Test
    fun `where it is on the screen follows the photo as it is moved and enlarged`() {
        assertNull(selection.boundsAt(Rect(0f, 0f, 1000f, 500f)))
        selection.selectWords(TextPlace(0, 1, 0))
        assertNear(Rect(400f, 50f, 600f, 75f), selection.boundsAt(Rect(0f, 0f, 1000f, 500f)))
        assertNear(Rect(1100f, 100f, 1500f, 150f), selection.boundsAt(Rect(300f, 0f, 2300f, 1000f)))
        assertEquals(Offset(0.5f, 0.25f), Rect(300f, 0f, 2300f, 1000f).onPhoto(Offset(1300f, 500f)))
    }

    @Test
    fun `a finger is among the letters of the nearest line, however far off it is`() {
        fun assertHeld(
            expected: Offset,
            x: Double,
            y: Double,
        ) {
            selection.hold(at(x, y))
            assertEquals(0f, (checkNotNull(selection.held) - expected).getDistance(), 1e-5f)
        }
        assertHeld(at(0.4, 0.125), 0.4, 0.16)
        assertHeld(at(0.6, 0.125), 0.9, 0.0)
        assertHeld(at(0.2, 0.325), 0.2, 0.9)
        assertTrue(selection.isHeld)
        selection.letGo()
        assertFalse(selection.isHeld)
    }

    private fun assertNear(
        expected: Rect,
        actual: Rect?,
    ) {
        assertEquals(expected.left, actual?.left ?: 0f, 0.1f)
        assertEquals(expected.top, actual?.top ?: 0f, 0.1f)
        assertEquals(expected.right, actual?.right ?: 0f, 0.1f)
        assertEquals(expected.bottom, actual?.bottom ?: 0f, 0.1f)
    }
}
