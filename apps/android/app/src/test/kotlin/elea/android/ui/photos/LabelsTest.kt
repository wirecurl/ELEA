package elea.android.ui.photos

import elea.store.CityName
import elea.store.Destination
import elea.store.Place
import elea.store.PlaceNames
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Locale

class LabelsTest {
    private val day = 24 * 60 * 60 * 1000L

    private val munich = Place("Munich", "Bavaria", "DE", PlaceNames("München", "Bayern"))
    private val lyon = Place("Lyon", null, "FR")

    @Test
    fun `places go by the names of the language, or the only ones they have`() {
        assertEquals(PlaceNames("München", "Bayern"), munich.namesIn(Locale.forLanguageTag("de-AT")))
        assertEquals(PlaceNames("Munich", "Bavaria"), munich.namesIn(Locale.UK))
        assertEquals(PlaceNames("Munich", "Bavaria"), munich.namesIn(Locale.FRENCH))
        assertEquals(PlaceNames("Lyon"), lyon.namesIn(Locale.GERMAN))
        assertEquals("München", CityName("Munich", "München").nameIn(Locale.GERMAN))
        assertEquals("Munich", CityName("Munich", "München").nameIn(Locale.ENGLISH))
        assertEquals("Lyon", CityName("Lyon").nameIn(Locale.GERMAN))
    }

    @Test
    fun `where a trip went goes by the names of the language, or the only one there is`() {
        val nice = Destination.City("Nice", "Nizza")
        assertEquals("Nizza", nice.nameIn(Locale.forLanguageTag("de-CH")))
        assertEquals("Nice", nice.nameIn(Locale.FRENCH))
        assertEquals("Toskana", Destination.Region("Tuscany", "Toskana").nameIn(Locale.GERMAN))
        assertEquals("Lazio", Destination.Region("Lazio").nameIn(Locale.GERMAN))
        assertEquals(null, Destination.Countries(listOf("AT")).nameIn(Locale.GERMAN))
    }

    @Test
    fun `a place is found by what either language calls it, its region or its country`() {
        listOf("munich", "Münch", "munch", "Bavaria", "bayern", "Germany", "deutschland", "München, Bay", "").forEach {
            assertTrue(it, munich.isCalled(it))
        }
        listOf("Frankreich", "France", " lyon ").forEach { assertTrue(it, lyon.isCalled(it)) }
        assertFalse(munich.isCalled("Lyon"))
    }

    @Test
    fun `a day in the trash that has begun counts, and none once it is time`() {
        assertEquals(30, daysUntil(at = 30 * day, now = 0))
        assertEquals(30, daysUntil(at = 30 * day, now = 1))
        assertEquals(29, daysUntil(at = 30 * day, now = day))
        assertEquals(1, daysUntil(at = day, now = day - 1))
        assertEquals(0, daysUntil(at = day, now = day))
        assertEquals("late", 0, daysUntil(at = day, now = 5 * day))
    }
}
