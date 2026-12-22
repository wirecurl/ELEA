package elea.android.ui.components

import org.junit.Assert.assertEquals
import org.junit.Test

class InitialsTest {
    @Test
    fun `takes the first and the last word`() {
        assertEquals("AB", initials("Anna Beispiel"))
        assertEquals("AB", initials("  anna   maria\tbeispiel "))
    }

    @Test
    fun `takes one letter of a single word`() = assertEquals("Ö", initials("ömer"))

    @Test
    fun `keeps letters whole that take two chars`() = assertEquals("𝐀B", initials("𝐀nna Beispiel"))

    @Test
    fun `has none for a blank name`() = assertEquals("", initials("  "))
}
