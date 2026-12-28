package elea.android.ui.photos.edit

import elea.engine.Colour
import elea.engine.Setting
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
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
}
