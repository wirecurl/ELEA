package elea.engine

import elea.core.Place
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class PickTest {
    private val part = Part(0, 0, 5, 5)

    private fun pixels(vararg colour: Int): ByteArray =
        ByteArray(part.width * part.height * 4) { (colour + 255)[it % 4].toByte() }

    @Test
    fun `an area counts for a place, as far as the photo goes`() {
        assertEquals(Part(137, 287, 164, 314), patchAround(Place(0.075, 0.15), 2000, 1000))
        assertEquals(Part(0, 0, 14, 14), patchAround(Place(0.0, 0.0), 2000, 1000))
        assertNull(patchAround(Place(0.5, 0.5), 2000, 1000))
        assertNull(patchAround(Place(-0.1, 0.2), 2000, 1000))
    }

    @Test
    fun `grey in the light of a lamp becomes grey, in either space`() {
        assertEquals(Balance(0.0, 0.0), whiteOf(pixels(128, 128, 128), part, Space.SRGB))
        val lamplit = whiteOf(pixels(200, 180, 150), part, Space.SRGB) as Balance
        val wide = whiteOf(pixels(200, 180, 150), part, Space.DISPLAY_P3) as Balance
        assert(lamplit.temperature < -20 && wide.temperature < lamplit.temperature) { "$lamplit, $wide" }
    }

    @Test
    fun `what cannot be grey says why`() {
        assertEquals(Unpicked.TOO_BRIGHT, whiteOf(pixels(255, 255, 250), part, Space.SRGB))
        assertEquals(Unpicked.TOO_DARK, whiteOf(pixels(9, 8, 6), part, Space.SRGB))
        assertEquals(Unpicked.TOO_COLOURFUL, whiteOf(pixels(220, 30, 20), part, Space.SRGB))
        assertThrows(RuntimeException::class.java) { whiteOf(ByteArray(8), part, Space.SRGB) }
    }
}
