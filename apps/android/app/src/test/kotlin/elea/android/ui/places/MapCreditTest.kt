package elea.android.ui.places

import org.junit.Assert.assertEquals
import org.junit.Test

class MapCreditTest {
    @Test
    fun `the credits lead to the terms of the map and to the licence of the names`() {
        assertEquals(
            listOf(
                "https://www.openstreetmap.org/copyright",
                "https://openmaptiles.org/",
                "https://openfreemap.org/",
                "https://www.geonames.org/",
                "https://creativecommons.org/licenses/by/4.0/",
            ),
            MapSource.entries.map { it.link },
        )
    }
}
