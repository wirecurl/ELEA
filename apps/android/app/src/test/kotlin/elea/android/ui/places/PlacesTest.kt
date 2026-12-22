package elea.android.ui.places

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
    fun `countries come by their name, and their places in the order they had`() {
        val names = mapOf("AT" to "Österreich", "DE" to "Deutschland", "PT" to "Portugal")
        val places =
            listOf("PT", "DE", "AT", "DE").mapIndexed { index, country ->
                placeAt(index.toLong(), 0.0, 0.0, country = country)
            }
        val german = Collator.getInstance(Locale.GERMAN)
        val countries = byCountry(places, names::getValue, german)
        assertEquals(listOf("Deutschland", "Österreich", "Portugal"), countries.map { it.first })
        assertEquals(listOf(1L, 3L), countries.first().second.map { it.id })
    }
}
