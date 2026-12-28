package elea.android.ui.people

import elea.core.Area
import elea.store.Face
import elea.store.Guess
import elea.store.GuessedFace
import elea.store.People
import elea.store.PersonSummary
import elea.store.SeenFace
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class NamesTest {
    private fun ids(people: List<PersonSummary>) = people.map { it.person.id }

    @Test
    fun `a name is the same whatever its case, accents and the space around it`() {
        assertTrue(isSameName("Zoë", " zoe "))
        assertTrue("however the accent is written", isSameName("Zoë", "Zoë"))
        assertTrue(isSameName("JÖRG", "jörg"))
        assertFalse(isSameName("Anna", "Annabel"))
        assertFalse(isSameName("Anna B", "Annab"))
    }

    @Test
    fun `finds people by a part of their name`() {
        val people = listOf(person("Anna"), person("Zoë Hahn"), person(null, id = "x"))
        assertEquals(listOf("Zoë Hahn"), ids(people.matching("zoe")))
        assertEquals(listOf("Anna", "Zoë Hahn"), ids(people.matching(" AN").plus(people.matching("hahn"))).distinct())
        assertEquals("all with a name", listOf("Anna", "Zoë Hahn"), ids(people.matching("")))
        assertEquals(emptyList<String>(), ids(people.matching("Ben")))
    }

    @Test
    fun `offers those with a name in the order of names, also hidden ones`() {
        val people =
            listOf(person("Cleo"), person("ben", hidden = true), person(null, id = "x"), person("Anna", id = "1"))
        assertEquals(listOf("1", "ben", "Cleo"), ids(people.choices(String.CASE_INSENSITIVE_ORDER)))
        assertEquals(listOf("ben", "Cleo"), ids(people.choices(String.CASE_INSENSITIVE_ORDER, except = "1")))
    }

    @Test
    fun `lists the hidden ones apart, whether they have a name or not`() {
        val groups =
            PeopleGroups(
                listOf(
                    person("Anna"),
                    person("Ben", hidden = true),
                    person(null, id = "x"),
                    person(null, id = "y", hidden = true),
                ),
            )
        assertEquals(listOf("Anna"), ids(groups.named))
        assertEquals(listOf("x"), ids(groups.unnamed))
        assertEquals(listOf("Ben", "y"), ids(groups.hidden))
    }

    @Test
    fun `who has a name stays, else who is in more photos`() {
        val (anna, ben) = person("Anna", count = 1) to person("Ben", count = 5)
        val (few, many) = person(null, id = "few", count = 2) to person(null, id = "many", count = 9)
        assertEquals(anna to many, keptFirst(anna to many))
        assertEquals(anna to many, keptFirst(many to anna))
        assertEquals(ben to anna, keptFirst(anna to ben))
        assertEquals(many to few, keptFirst(few to many))
        assertEquals("as they came when nothing tells them apart", few to few, keptFirst(few to few))
    }

    @Test
    fun `tells why nobody is there`() {
        fun absence(
            complete: Boolean,
            finds: Boolean?,
            vararg people: PersonSummary,
        ) = People(people.toList(), complete, finds).absence
        assertEquals(NoPeople.UNKNOWN, absence(complete = false, finds = true))
        assertEquals("they may be on their way", NoPeople.UNKNOWN, absence(complete = false, finds = false))
        assertEquals("the server has not said", NoPeople.UNKNOWN, absence(complete = true, finds = null))
        assertEquals(NoPeople.OFF, absence(complete = true, finds = false))
        assertEquals(NoPeople.NONE, absence(complete = true, finds = true))
        assertNull("those found stay when it is off", absence(complete = true, finds = false, person("Anna")))
        assertNull(absence(complete = false, finds = null, person("Anna")))
    }

    private fun seen(
        id: String,
        name: String? = null,
        isGrouped: Boolean = name != null,
        isCutAway: Boolean = false,
        isDrawnHere: Boolean = false,
    ) = SeenFace(
        Face(id.hashCode().toLong(), 0),
        id,
        if (isGrouped) person(name, id = "p$id").person else null,
        if (isCutAway) null else Area(0.1, 0.1, 0.1, 0.1),
        isDrawnHere,
    )

    @Test
    fun `shows those with a name or a guess before the ones nobody knows`() {
        val faces = listOf(seen("a", "Anna"), seen("b"), seen("c", isGrouped = true), seen("d"))
        val guesses = listOf("a", "c", "d").map { GuessedFace(it, Guess("p", "Ben")) } + GuessedFace("b")

        fun shown(vararg denied: Pair<String, String>) =
            SortedFaces(photoFaces(faces, guesses, denied.toSet())).run {
                known.map { it.seen.id to it.guess?.name } to unknown.map { it.seen.id to it.guess?.name }
            }
        assertEquals(listOf("a" to null, "c" to "Ben", "d" to "Ben") to listOf("b" to null), shown())
        assertEquals(
            "a denied one is not asked again",
            listOf("a" to null, "d" to "Ben") to listOf("b" to null, "c" to null),
            shown("c" to "p"),
        )
        assertEquals("but about somebody else it is", shown(), shown("c" to "q"))
    }

    @Test
    fun `whom an edit cut away comes last, and only with a name`() {
        val faces = listOf(seen("a", "Anna", isCutAway = true), seen("b", isCutAway = true), seen("c", "Cleo"))
        val sorted = SortedFaces(photoFaces(faces, known = emptyList(), denied = emptySet()))
        assertEquals(listOf("c"), sorted.known.map { it.seen.id })
        assertEquals(emptyList<PhotoFace>(), sorted.unknown)
        assertEquals(listOf("a"), sorted.away.map { it.seen.id })
    }

    @Test
    fun `nobody is there without faces or with only those an edit cut away before they had a name`() {
        fun isEmpty(vararg faces: SeenFace) =
            SortedFaces(photoFaces(faces.toList(), known = emptyList(), denied = emptySet())).isEmpty
        assertTrue(isEmpty())
        assertTrue(isEmpty(seen("a", isCutAway = true)))
        assertFalse(isEmpty(seen("a", "Anna", isCutAway = true)))
        assertFalse("somebody nobody knows is somebody", isEmpty(seen("a")))
    }

    @Test
    fun `a frame somebody drew is known by the server or this phone`() {
        val faces = listOf(seen("a"), seen("b"), seen("c", isDrawnHere = true))
        val known = listOf(GuessedFace("a", drawn = true), GuessedFace("b"))
        val drawn = photoFaces(faces, known, denied = emptySet()).filter { it.isDrawn }
        assertEquals(listOf("a", "c"), drawn.map { it.seen.id })
    }

    @Test
    fun `a face in two versions is wanted in the later one`() {
        val wanted = wantedOf(listOf(Face(1, version = 1), Face(2, version = 1), Face(1, version = 2)))
        assertEquals(listOf(1L, 2L), wanted.keys.toList())
        assertEquals(listOf(2, 1), wanted.versions.toList())
    }
}
