package elea.android.ui.albums

import elea.android.R
import elea.android.ui.components.nameOf
import elea.android.ui.components.nameProblem
import elea.store.Album
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class AlbumNamesTest {
    @Test
    fun `takes what is around a name away, and what the server refuses in it`() {
        assertEquals("Lisbon 2024", nameOf("  Lisbon\t2024\n"))
        assertEquals("", nameOf("  \u0007 "))
    }

    @Test
    fun `says what is wrong with a name`() {
        assertNull(nameProblem("a"))
        assertEquals(R.string.name_missing, nameProblem(""))
        assertNull(nameProblem("ü".repeat(100)))
        assertEquals(R.string.name_too_long, nameProblem("a".repeat(101)))
        assertNull("an emoji is one character", nameProblem("🏖".repeat(100)))
    }

    @Test
    fun `finds albums by a part of their name`() {
        val albums = listOf("Summer in Lisbon", "Übersee", "Winter").map { Album(it, it, 0, null) }

        fun found(sought: String) = albumsMatching(albums, sought).map { it.name }
        assertEquals(3, found("  ").size)
        assertEquals(listOf("Summer in Lisbon"), found("lisb "))
        assertEquals(listOf("Übersee"), found("übER"))
        assertEquals(emptyList<String>(), found("x"))
    }
}
