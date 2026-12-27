package elea.android.ui.photos

import elea.android.ui.photos.viewer.offered
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class KeywordOfferTest {
    private val used = listOf("See", "Seerose", "Zoo", "Bär", "Berg", "Boot", "Haus", "Hund")

    @Test
    fun `offers the usual ones before anything is typed, without those there already`() {
        val offer = offered("", used, has = listOf("SEE"))
        assertEquals(listOf("Seerose", "Zoo", "Bär", "Berg", "Boot", "Haus"), offer.known)
        assertNull(offer.new)
        assertNull(offer.same)
    }

    @Test
    fun `one typed in full comes first and is not made anew`() {
        val offer = offered(" rose", listOf("Seerose", "Rose"), has = emptyList())
        assertEquals(listOf("Rose", "Seerose"), offer.known)
        assertEquals("Rose", offer.same)
        assertNull(offer.new)
    }

    @Test
    fun `offers what is typed as a new one, unless it is there or cannot be one`() {
        assertEquals("Am See", offered("Am  See ", used, has = emptyList()).new)
        assertEquals("Bar is another word", listOf("Bär"), offered("bar", used, has = emptyList()).known)
        assertEquals("bar", offered("bar", used, has = emptyList()).new)
        assertNull(offered("see", used, has = listOf("See")).new)
        assertNull(offered("x".repeat(101), used, has = emptyList()).new)
    }
}
