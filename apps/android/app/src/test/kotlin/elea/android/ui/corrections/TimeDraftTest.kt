package elea.android.ui.corrections

import elea.store.Correction
import elea.store.Moment
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneOffset

class TimeDraftTest {
    private val now = millis("2026-05-10T12:00:00")

    private fun millis(local: String) = LocalDateTime.parse(local).toInstant(ZoneOffset.UTC).toEpochMilli()

    private fun moment(
        local: String,
        offset: Int? = 7200,
    ) = Moment(millis(local), offset)

    private fun TimeDraft.shifted(
        days: String = "",
        hours: String = "",
        minutes: String = "",
        isLater: Boolean = true,
    ) = copy(mode = TimeMode.SHIFT, days = days, hours = hours, minutes = minutes, isLater = isLater)

    @Test
    fun `begins with the time of a single photo, to the second`() {
        val draft = draftOf(listOf(moment("2024-05-31T23:30:07.250")))
        assertEquals(TimeMode.SET, draft.mode)
        assertEquals(LocalDate.of(2024, 5, 31), draft.day)
        assertEquals(LocalTime.of(23, 30), draft.time)
        assertEquals("07", draft.seconds)
        assertEquals(7200, draft.offset)
    }

    @Test
    fun `begins with a shift for several, and with an offset only if all have it`() {
        val draft = draftOf(listOf(moment("2024-06-02T10:00:00"), null, moment("2024-05-31T23:30:00")))
        assertEquals(TimeMode.SHIFT, draft.mode)
        assertEquals("the first of them", LocalDate.of(2024, 5, 31), draft.day)
        assertEquals(7200, draft.otherOffset)
        assertNull(draftOf(listOf(moment("2024-06-02T10:00:00"), moment("2024-06-02T10:00:00", null))).otherOffset)
        assertNull(draftOf(listOf(moment("2024-06-02T10:00:00", null), moment("2024-06-02T10:00:00"))).offset)
    }

    @Test
    fun `without any time there is one to set, and no day to begin with`() {
        val draft = draftOf(listOf(null, null))
        assertEquals(TimeMode.SET, draft.mode)
        assertNull(draft.day)
        assertNull(draft.correction())
        val day = LocalDate.of(1999, 12, 31)
        assertEquals(Correction.SetTime(day.atTime(12, 0), null), draft.copy(day = day).correction())
    }

    @Test
    fun `the fraction of a second stays while the rest does`() {
        val exact = LocalDateTime.parse("2024-05-31T23:30:07.250123456")
        val draft = draftOf(listOf(moment("2024-05-31T23:30:07.250")))
        assertEquals("the server keeps it all", Correction.SetOffset(3600), draft.copy(offset = 3600).correction(exact))
        assertEquals(Correction.SetTime(exact, null), draft.copy(offset = null).correction(exact))
        val another = Correction.SetTime(LocalDateTime.parse("2024-05-31T23:30:08"), 7200)
        assertEquals("not of another time", another, draft.copy(seconds = "8").correction(exact))
    }

    @Test
    fun `what a clock skipped or had twice is taken as it is written`() {
        // In Berlin there was no such time, but the camera may have shown it.
        val skipped = moment("2024-03-31T02:30:00", 3600)
        val hour = draftOf(listOf(skipped)).shifted(hours = "1").correction() ?: error("none")
        assertEquals(moment("2024-03-31T03:30:00", 3600), hour.of(skipped))
        val set = draftOf(listOf(skipped)).copy(offset = 7200).correction()
        assertEquals(moment("2024-03-31T02:30:00", 7200), set?.of(skipped))
    }

    @Test
    fun `a shift needs whole numbers that are not too large`() {
        val draft = draftOf(listOf(moment("2024-05-31T23:30:00"), moment("2024-05-31T23:31:00")))
        assertEquals(
            Correction.ShiftTime(-(86400L + 2 * 3600 + 3 * 60)),
            draft.shifted("1", "2", "3", false).correction(),
        )
        assertEquals(Correction.ShiftTime(0), draft.shifted().correction())
        assertNull(draft.shifted(hours = "24").correction())
        assertNull(draft.shifted(minutes = "60").correction())
        assertNull(draft.shifted(days = "100000").correction())
        assertEquals("beyond an Int", Correction.ShiftTime(99_999 * 86400L), draft.shifted(days = "99999").correction())
        assertNull(numberIn("99999999999", 59))
        assertNull(draft.copy(mode = TimeMode.SET, seconds = "60").correction())
        assertNull("no offset is chosen yet", draft.copy(mode = TimeMode.OFFSET, otherOffset = null).correction())
    }

    @Test
    fun `shows the first and the last, over a year's end`() {
        val moments =
            listOf(moment("2023-12-31T23:59:59"), null, moment("2023-12-30T10:00:00"), moment("2023-12-31T08:00:00"))
        val preview = previewOf(moments, Correction.ShiftTime(3600), now)
        assertEquals(
            listOf(
                Outcome(moments[2], moment("2023-12-30T11:00:00")),
                Outcome(moments[0], moment("2024-01-01T00:59:59")),
            ),
            preview.outcomes,
        )
        assertFalse(preview.isRefused)
        assertFalse(preview.isUnchanged)
    }

    @Test
    fun `shows one where there are no two`() {
        val one = listOf(null, moment("2024-05-31T23:30:00"))
        assertEquals(1, previewOf(one, Correction.ShiftTime(60), now).outcomes.size)
        val time = Correction.SetTime(LocalDateTime.parse("2024-05-31T23:30:00"), null)
        val undated = previewOf(listOf(null, null), time, now)
        assertEquals(listOf(Outcome(null, moment("2024-05-31T23:30:00", null))), undated.outcomes)
        assertFalse(undated.isUnchanged)
    }

    @Test
    fun `refuses what is before 1800 or after tomorrow, for any of them`() {
        fun refused(
            local: String,
            seconds: Long,
        ) = previewOf(listOf(moment("2020-01-01T00:00:00"), moment(local)), Correction.ShiftTime(seconds), now)
            .isRefused
        assertFalse(refused("1800-01-01T00:00:01", -1))
        assertTrue(refused("1800-01-01T00:00:00", -1))
        assertFalse(refused("2026-05-11T11:59:59", 1))
        assertTrue(refused("2026-05-11T12:00:00", 1))
        assertTrue("beyond any calendar", refused("2026-05-11T12:00:00", 99_999 * 86400L))
    }

    @Test
    fun `an offset changes also where the time itself is not plausible`() {
        val broken = moment("2099-01-01T00:00:00", null)
        val preview = previewOf(listOf(broken), Correction.SetOffset(3600), now)
        assertFalse(preview.isRefused)
        assertFalse(preview.isUnchanged)
    }

    @Test
    fun `knows when nothing would change`() {
        val moments = listOf(moment("2024-05-31T23:30:00"), null)
        assertTrue(previewOf(moments, Correction.ShiftTime(0), now).isUnchanged)
        assertTrue(previewOf(moments, Correction.SetOffset(7200), now).isUnchanged)
        assertFalse(previewOf(moments, Correction.SetOffset(3600), now).isUnchanged)
    }
}
