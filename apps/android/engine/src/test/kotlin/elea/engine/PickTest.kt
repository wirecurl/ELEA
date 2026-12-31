package elea.engine

import elea.core.Place
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import kotlin.math.pow
import kotlin.math.round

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
        assertEquals(Chosen(Balance(0.0, 0.0)), whiteOf(pixels(128, 128, 128), part, Space.SRGB))
        val lamplit = balanceOf(Space.SRGB)
        val wide = balanceOf(Space.DISPLAY_P3)
        assert(lamplit.temperature < -20 && wide.temperature < lamplit.temperature) { "$lamplit, $wide" }
    }

    private fun balanceOf(
        space: Space,
        base: Base = Base.PICTURE,
        pixels: ByteArray = pixels(200, 180, 150),
    ) = (whiteOf(pixels, part, space, base) as Chosen).what

    @Test
    fun `white balance reaches further on the light, and is told on its scale`() {
        val lamplit = pixels(190, 145, 80)
        assertEquals(Unpicked.TOO_COLOURFUL, whiteOf(lamplit, part, Space.SRGB))
        val balance = balanceOf(Space.SRGB, Base.LIGHT, lamplit)
        assert(balance.temperature < -80 && balance.temperature > -100) { "$balance" }
    }

    @Test
    fun `a colour for a mask is that of the surface, whatever light falls on it`() {
        val (bright, shaded) = listOf(pixels(200, 60, 50), pixels(110, 30, 25)).map { tintOf(it, part, Space.SRGB) }
        val (red, inShade) = listOf(bright, shaded).map { (it as Chosen).what }
        assertEquals(red.red, inShade.red, 1.0)
        assertEquals(red.yellow, inShade.yellow, 1.0)
        assertEquals(Unpicked.TOO_DARK, tintOf(pixels(3, 2, 2), part, Space.SRGB))
        assertThrows(RuntimeException::class.java) { tintOf(ByteArray(8), part, Space.SRGB) }
    }

    @Test
    fun `what cannot be grey says why`() {
        assertEquals(Unpicked.TOO_BRIGHT, whiteOf(pixels(255, 255, 250), part, Space.SRGB))
        assertEquals(Unpicked.TOO_DARK, whiteOf(pixels(9, 8, 6), part, Space.SRGB))
        assertEquals(Unpicked.TOO_COLOURFUL, whiteOf(pixels(220, 30, 20), part, Space.SRGB))
        assertThrows(RuntimeException::class.java) { whiteOf(ByteArray(8), part, Space.SRGB) }
    }

    @Test
    fun `the ranges of a colour are found by the light it is in`() {
        val shirt = rangesOf(pixels(190, 30, 40), part, Space.SRGB, Colour.PLAIN)
        assertEquals(listOf(AimedRange(ColourRange.RED, 1.0)), shirt)
        val sea = rangesOf(pixels(40, 140, 170), part, Space.SRGB, Colour.PLAIN)
        assertEquals(listOf(ColourRange.AQUA, ColourRange.BLUE), sea.map { it.range })
        assert(sea[1].share > 0.3 && sea[1].share < 1) { "$sea" }
        val warm = Colour.PLAIN.with(Setting.TEMPERATURE, 100.0)
        assertEquals(ColourRange.ORANGE, rangesOf(pixels(200, 180, 150), part, Space.SRGB, warm).first().range)
        val aimed = { temperature: Double, base: Base ->
            val colour = Colour.PLAIN.with(Setting.TEMPERATURE, temperature).startingFrom(base)
            rangesOf(pixels(40, 140, 170), part, Space.SRGB, colour).map { it.range to round(it.share * 100) }
        }
        assertEquals("on its scale", aimed(60 + 80 * (35.0 / 75).pow(2), Base.PICTURE), aimed(60.0, Base.LIGHT))
        assertNotEquals(aimed(60.0, Base.PICTURE), aimed(60.0, Base.LIGHT))
        assertEquals(emptyList<AimedRange>(), rangesOf(pixels(128, 128, 128), part, Space.SRGB, Colour.PLAIN))
    }
}
