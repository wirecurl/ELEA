package elea.android.ui.photos.edit

import elea.engine.Colour
import elea.engine.Part
import elea.engine.Refining
import elea.engine.Setting
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class RefineTest {
    @Test
    fun `only noise and sharpness are drawn before light and colour`() {
        val sharp = Colour.PLAIN.with(Setting.SHARPNESS, 40.0).with(Setting.SHARPNESS_RADIUS, 2.0)
        val lit = sharp.with(Setting.EXPOSURE, 1.0).with(Setting.VIGNETTE, -20.0)
        assertEquals("nothing is drawn again for other light", sharp.refinement, lit.refinement)
        assertEquals(40.0, checkNotNull(lit.refinement)[Setting.SHARPNESS], 0.0)
        assertEquals(2.0, checkNotNull(lit.refinement)[Setting.SHARPNESS_RADIUS], 0.0)
        assertEquals(0.0, checkNotNull(lit.refinement)[Setting.EXPOSURE], 0.0)
    }

    @Test
    fun `without any there is nothing to draw`() {
        assertNull(Colour.PLAIN.refinement)
        assertNull(Colour.PLAIN.with(Setting.EXPOSURE, 1.0).refinement)
        assertNull("a radius of nothing", Colour.PLAIN.with(Setting.SHARPNESS_RADIUS, 2.0).refinement)
    }

    @Test
    fun `each of them is enough`() =
        REFINES.forEach { assertEquals(5.0, checkNotNull(Colour.PLAIN.with(it, 5.0).refinement)[it], 0.0) }

    @Test
    fun `a part of a photo never needs more around it than is read for it`() {
        // The engine takes the most it knows for more than that.
        val most = """{"sharpness": {"amount": 1e3, "radius": 1e3, "protection": 0}, "noise": 1e3, "colorNoise": 1e3}"""
        for (scale in listOf(1.0, 0.75, 0.5, 0.25)) {
            checkNotNull(Refining.of(most, 6000, 4000, scale)).use { refining ->
                for (from in 1600 until 1600 + GRID * GRID step GRID) {
                    val part = Part(from, from, from + 688, from + 688)
                    val needs = refining.needs(part)
                    val reach =
                        listOf(
                            part.left - needs.left,
                            part.top - needs.top,
                            needs.right - part.right,
                            needs.bottom - part.bottom,
                        )
                    assertTrue("$part at $scale needs $reach", reach.all { it in 1..REACH })
                }
            }
        }
    }
}
