package elea.core

import org.junit.Assert.assertEquals
import org.junit.Test

class AreaTest {
    private val area = Area(0.25, 0.25, 0.5, 0.5)

    @Test
    fun `the overlap is what two share of all they cover`() {
        assertEquals(1.0, area.overlap(area), 0.0)
        assertEquals(0.25, area.overlap(Area(0.25, 0.25, 0.25, 0.25)), 0.0)
        assertEquals(1.0 / 3, area.overlap(Area(0.5, 0.25, 0.5, 0.5)), 1e-12)
        assertEquals("side by side", 0.0, area.overlap(Area(0.75, 0.25, 0.25, 0.5)), 0.0)
        assertEquals("apart both ways", 0.0, area.overlap(Area(0.8, 0.8, 0.1, 0.1)), 0.0)
        assertEquals("nothing", 0.0, Area(0.1, 0.1, 0.0, 0.0).overlap(Area(0.1, 0.1, 0.0, 0.0)), 0.0)
    }
}
