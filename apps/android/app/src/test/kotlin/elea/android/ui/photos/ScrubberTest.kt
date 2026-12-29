package elea.android.ui.photos

import elea.store.Month
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.YearMonth

class ScrubberTest {
    private fun months(vararg months: String) = months.map { Month(YearMonth.parse(it), 0, 1, emptyList(), 0) }

    private fun marks(
        months: List<Month>,
        vararg progress: Float,
    ) = yearMarks(months, progress::get, height = 100f, gap = 10f).map { it.year to it.offset }

    @Test
    fun `labels each year at its newest month`() =
        assertEquals(
            listOf(2024 to 0f, 2023 to 50f, 2021 to 80f),
            marks(months("2024-05", "2024-01", "2023-12", "2023-02", "2021-06"), 0f, 0.2f, 0.5f, 0.7f, 0.8f),
        )

    @Test
    fun `leaves out years whose labels would touch`() =
        assertEquals(
            listOf(2024 to 0f, 2022 to 12f),
            marks(months("2024-05", "2023-01", "2022-12", "2021-02"), 0f, 0.05f, 0.12f, 0.2f),
        )

    @Test
    fun `an empty timeline has none`() = assertEquals(emptyList<Pair<Int, Float>>(), marks(emptyList()))

    @Test
    fun `durations read like on a clock`() =
        assertEquals(
            listOf("0:00", "0:05", "0:06", "12:34", "1:02:03"),
            listOf(0L, 5_400, 5_500, 754_000, 3_723_000).map(::formatDuration),
        )

    @Test
    fun `places in a video are told to a tenth of a second`() =
        assertEquals(
            listOf("0:00,0", "0:05,4", "0:06,0", "12:34,1", "1:02:03,0"),
            listOf(0L, 5_449, 5_950, 754_050, 3_722_960).map { formatTenths(it, ',') },
        )

    /** Scrolls [speed] pixels a millisecond for half a second past a window of 1000, in steps of 8 ms. */
    private fun Pace.scroll(
        speed: Int,
        from: Long = 0,
    ) = (0L..500L step 8).count { isFar((it * speed).toInt(), height = 1000, millis = from + it) }

    @Test
    fun `scrolls far only when it goes fast`() {
        assertEquals(0, Pace().scroll(speed = 2))
        assertTrue(Pace().scroll(speed = 3) > 0)
        assertTrue("back up as well", Pace().scroll(speed = -3) > 0)
    }

    @Test
    fun `steps in quick succession are not fast`() {
        val pace = Pace()
        val steps = listOf(0L, 1L, 16L, 17L, 32L, 33L, 48L, 49L, 64L, 65L, 80L, 81L, 96L, 97L, 112L)
        assertEquals(0, steps.withIndex().count { (index, at) -> pace.isFar(index * 10, height = 1000, millis = at) })
    }

    @Test
    fun `a jump after a rest is not fast`() {
        val pace = Pace()
        pace.scroll(speed = 1)
        assertFalse(pace.isFar(100_000, height = 1000, millis = 5_000))
        assertFalse(pace.isFar(100_010, height = 1000, millis = 5_120))
    }
}
