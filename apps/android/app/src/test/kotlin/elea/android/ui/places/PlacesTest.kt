package elea.android.ui.places

import elea.android.ui.photos.namesIn
import elea.store.Cover
import elea.store.Place
import elea.store.PlaceNames
import elea.store.PlaceSummary
import org.junit.Assert.assertEquals
import org.junit.Test
import java.text.Collator
import java.util.Locale

class PlacesTest {
    @Test
    fun `opens with the map unless the list was chosen`() {
        assertEquals(PlacesLayout.MAP, PlacesLayout.of(null))
        assertEquals(PlacesLayout.MAP, PlacesLayout.of("globe"))
        PlacesLayout.entries.forEach { assertEquals(it, PlacesLayout.of(it.key)) }
    }

    @Test
    fun `countries come by their name, and their places by how many photos they have`() {
        val names = mapOf("AT" to "Österreich", "DE" to "Deutschland", "PT" to "Portugal")
        val places =
            listOf("PT" to 1, "DE" to 2, "AT" to 1, "DE" to 5).mapIndexed { index, (country, count) ->
                placeAt(index.toLong(), 0.0, 0.0, count, country)
            }
        val german = Collator.getInstance(Locale.GERMAN)
        val countries = byCountry(places, names::getValue, Place::city, german)
        assertEquals(listOf("Deutschland", "Österreich", "Portugal"), countries.map { it.first })
        assertEquals(listOf(3L, 1L), countries.first().second.map { it.id })
    }

    @Test
    fun `places with as many photos come by the name that shows`() {
        fun place(
            id: Long,
            city: String,
            german: String?,
        ) = PlaceSummary(id, Place(city, null, "DE", german?.let(::PlaceNames)), 0.0, 0.0, 1, Cover(id, null))
        val places = listOf(place(1, "Cologne", "Köln"), place(2, "Essen", null), place(3, "Munich", "München"))

        fun shown(locale: Locale) =
            byCountry(places, { it }, { it.namesIn(locale).city }, Collator.getInstance(locale)).single().second.map {
                it.id
            }
        assertEquals(listOf(1L, 2L, 3L), shown(Locale.ENGLISH))
        assertEquals(listOf(2L, 1L, 3L), shown(Locale.GERMAN))
    }
}
