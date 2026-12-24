package elea.android.ui.guests

import org.junit.Assert.assertEquals
import org.junit.Test

class GuestTextsTest {
    @Test
    fun `a name of usual length stands in a sentence as it is`() {
        assertEquals("Mia", "Mia".withinSentence())
        assertEquals("x".repeat(40), "x".repeat(40).withinSentence())
    }

    @Test
    fun `a long name is cut, but no letter in two`() {
        assertEquals("x".repeat(39) + "…", "x".repeat(41).withinSentence())
        assertEquals("x".repeat(30) + "…", ("x".repeat(30) + " ".repeat(9) + "yy").withinSentence())
        assertEquals("x".repeat(38) + "…", ("x".repeat(38) + "😀😀").withinSentence())
    }
}
