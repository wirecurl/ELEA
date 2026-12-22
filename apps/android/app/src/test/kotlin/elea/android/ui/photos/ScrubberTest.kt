package elea.android.ui.photos

import elea.store.Month
import org.junit.Assert.assertEquals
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
}
