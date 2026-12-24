package elea.android.ui.corrections

import elea.store.Coordinates
import elea.store.Cover
import elea.store.KnownPlace
import elea.store.Place
import elea.store.PlaceNames
import elea.store.PlaceSummary
import org.junit.Assert.assertEquals
import org.junit.Test

class PlacesNamedTest {
    private fun known(
        id: Long,
        city: String,
        count: Int = 1,
    ) = PlaceSummary(id, Place(city, null, "DE"), 48.0, 11.0, count, Cover(id, null))

    private fun named(
        id: Long,
        city: String,
    ) = KnownPlace(id, Place(city, null, "DE"), Coordinates(48.0, 11.0))

    private fun ids(found: List<PlaceFound>) = found.map { it.place.id to it.isKnown }

    @Test
    fun `those of the library come first, the most photographed one before the rest, and none twice`() {
        val library = listOf(known(1, "Münster", 2), known(2, "München", 9), known(3, "Berlin", 99))
        val server = listOf(named(2, "München"), named(4, "Mundelsheim"))
        assertEquals(listOf(2L to true, 1L to true, 4L to false), ids(placesFound(library, server, "mun")))
    }

    @Test
    fun `without the server there are those of the library`() {
        assertEquals(listOf(1L to true), ids(placesFound(listOf(known(1, "Évora")), emptyList(), " evo ")))
        assertEquals(emptyList<Any>(), placesFound(listOf(known(1, "Évora")), emptyList(), "ora"))
    }

    @Test
    fun `both names find a place of the library, whatever the language`() {
        val munich = Place("Munich", "Bavaria", "DE", PlaceNames("München", "Bayern"))
        val library = listOf(PlaceSummary(1, munich, 48.0, 11.0, 1, Cover(1, null)))
        listOf("muni", "MÜNCH", "munch").forEach { assertEquals(it, 1, placesFound(library, emptyList(), it).size) }
        assertEquals(emptyList<Any>(), placesFound(library, emptyList(), "bay"))
    }

    @Test
    fun `many of the library leave room for those of the server`() {
        val library = List(20) { known(it.toLong(), "San $it", it) }
        val found = placesFound(library, listOf(named(99, "San Remo")), "san")
        assertEquals(listOf(19L, 18L, 17L, 16L, 99L), found.map { it.place.id })
    }
}
