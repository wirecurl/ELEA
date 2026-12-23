package elea.android.ui.search

import elea.android.ui.people.person
import org.junit.Assert.assertEquals
import org.junit.Test

class PeopleSheetTest {
    private val people =
        listOf(
            person("Cleo", shared = true),
            person("Anna"),
            person("Anna", id = "shared", shared = true),
            person("Ben", hidden = true),
            person(null, id = "x"),
        )

    private fun asked(vararg chosen: String) =
        askable(people, chosen.toList(), String.CASE_INSENSITIVE_ORDER).map { it.person.id }

    @Test
    fun `offers people with a name who are not hidden`() {
        assertEquals(listOf("Anna", "shared", "Cleo"), asked())
    }

    @Test
    fun `offers only those of the library of whom is chosen`() {
        assertEquals(listOf("Anna"), asked("Anna"))
        assertEquals(listOf("shared", "Cleo"), asked("Cleo"))
    }

    @Test
    fun `one who was hidden since can be taken out`() {
        assertEquals(listOf("Anna", "Ben"), asked("Ben"))
    }
}
