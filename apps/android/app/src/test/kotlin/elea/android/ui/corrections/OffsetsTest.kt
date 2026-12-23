package elea.android.ui.corrections

import elea.android.ui.components.Choice
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDate
import java.util.Locale

class OffsetsTest {
    private val summer = LocalDate.of(2024, 7, 3)
    private val winter = LocalDate.of(2024, 12, 3)

    private fun choices(
        day: LocalDate,
        extra: Int? = null,
        locale: Locale = Locale.ENGLISH,
    ) = offsetChoices(day, extra, locale)

    private fun List<Choice<Int>>.label(offset: Int) = single { it.value == offset }.label

    @Test
    fun `an offset is written in hours and minutes`() {
        assertEquals(
            listOf("UTC+00:00", "UTC+02:00", "UTC−05:30", "UTC+05:45"),
            listOf(0, 7200, -19800, 20700).map(::formatOffset),
        )
    }

    @Test
    fun `an offset is named after the zones that have it on that day`() {
        assertTrue(choices(summer).label(7200).startsWith("UTC+02:00 · Central European Summer Time"))
        assertTrue(choices(winter).label(3600).startsWith("UTC+01:00 · Central European Standard Time"))
        assertTrue(choices(summer, locale = Locale.GERMAN).label(7200).contains("Mitteleuropäische Sommerzeit"))
    }

    @Test
    fun `they go from west to east, each once, and hold those of the other half of the year`() {
        val offsets = choices(summer).map { it.value }
        assertEquals(offsets.sorted().distinct(), offsets)
        assertTrue(offsets.containsAll(listOf(-39600, -12600, 0, 20700, 50400)))
        // Newfoundland in winter and in summer.
        assertTrue(offsets.containsAll(listOf(-12600, -9000)))
    }

    @Test
    fun `an offset no zone has is there when a photo has it`() {
        assertEquals("UTC+01:23", choices(summer, extra = 4980).label(4980))
        assertEquals(choices(summer).map { it.value }, choices(summer, extra = 7200).map { it.value })
    }

    @Test
    fun `a day before the zones, a leap day too, has those of today`() {
        assertEquals(
            choices(LocalDate.of(1980, 2, 29)).map { it.value },
            choices(LocalDate.of(1804, 2, 29)).map { it.value },
        )
        // Without it, Berlin would be at UTC+00:53.
        assertFalse(choices(LocalDate.of(1850, 5, 1)).any { it.value % 900 != 0 })
    }

    @Test
    fun `is found by its number or its name`() {
        fun found(sought: String) = choices(summer).filter { it.isOffset(sought) }.map { it.value }
        assertEquals(listOf(25200), found("+7"))
        assertEquals(listOf(-12600), found("-3:30").filter { it < 0 })
        assertEquals(listOf(-12600), found("UTC−3:30"))
        assertTrue(7200 in found("central european summer"))
        assertTrue(7200 in found("+02"))
        assertTrue(0 in found("utc+0"))
        assertEquals(emptyList<Int>(), found("+27"))
        assertEquals("nothing typed", choices(summer).size, found("").size)
    }
}
