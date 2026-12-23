package elea.android.ui.photos

import org.junit.Assert.assertEquals
import org.junit.Test

class LabelsTest {
    private val day = 24 * 60 * 60 * 1000L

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
