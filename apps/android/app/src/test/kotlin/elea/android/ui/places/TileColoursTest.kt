package elea.android.ui.places

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class TileColoursTest {
    private val sea = floatArrayOf(170f, 211f, 223f)

    /** What becomes of the red, green and blue of a [colour]. */
    private fun drawn(
        colour: FloatArray,
        dark: Boolean,
    ): FloatArray {
        val matrix = tileColours(dark)
        return FloatArray(3) { row ->
            (0..2).sumOf { (matrix[row, it] * colour[it]).toDouble() }.toFloat() + matrix[row, 4]
        }
    }

    private fun FloatArray.spread() = max() - min()

    @Test
    fun `tiles keep 35 percent of their colour and all of their brightness in the light`() {
        assertEquals(sea.spread() * 0.35f, drawn(sea, dark = false).spread(), 0.1f)
        for (grey in listOf(0f, 90f, 255f)) {
            assertArrayEquals(FloatArray(3) { grey }, drawn(FloatArray(3) { grey }, dark = false), 0.1f)
        }
    }

    @Test
    fun `in the dark they are dimmed as in the web app, with as much colour`() {
        assertEquals(sea.spread() * 0.35f * 0.8f * 1.1f, drawn(sea, dark = true).spread(), 0.1f)
        val white = (0.8f - 0.5f) * 1.1f + 0.5f
        assertArrayEquals(FloatArray(3) { 255 * white }, drawn(FloatArray(3) { 255f }, dark = true), 0.1f)
    }
}
