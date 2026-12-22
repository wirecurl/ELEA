package elea.android.ui.places

import elea.store.Cover
import elea.store.Place
import elea.store.PlaceSummary
import org.junit.Assert.assertEquals
import org.junit.Test
import java.text.Collator
import java.util.Locale

internal fun placeAt(
    id: Long,
    latitude: Double,
    longitude: Double,
    count: Int = 1,
    country: String = "DE",
) = PlaceSummary(id, Place("City $id", null, country), latitude, longitude, count, Cover(id, null))

class PlacesTest {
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
