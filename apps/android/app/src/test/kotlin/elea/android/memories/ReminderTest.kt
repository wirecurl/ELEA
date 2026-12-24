package elea.android.memories

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZonedDateTime

class ReminderTest {
    private val berlin = ZoneId.of("Europe/Berlin")

    private fun at(
        text: String,
        zone: ZoneId = berlin,
    ): ZonedDateTime = LocalDateTime.parse(text).atZone(zone)

    private fun day(text: String): LocalDate = LocalDate.parse(text)

    private val on = Reminder(isOn = true, chosenAt = at("2026-12-01T12:00").toInstant())

    @Test
    fun `off, it is never due`() {
        assertNull(Reminder().due(at("2026-12-24T08:00")))
    }

    @Test
    fun `is due today until the user was told, then tomorrow`() {
        val now = at("2026-12-24T08:00")
        assertEquals(at("2026-12-24T09:00"), on.due(now))
        assertEquals(at("2026-12-25T09:00"), on.with(day("2026-12-24")).due(now))
        assertEquals(at("2026-12-25T09:00"), on.with(day("2026-12-24")).due(at("2026-12-24T23:59:59.999")))
        assertEquals(at("2026-12-25T09:00"), on.with(day("2026-12-24")).due(at("2026-12-25T00:00")))
    }

    @Test
    fun `is due at once when the phone was off at the time`() {
        assertEquals(at("2026-12-24T09:00"), on.with(day("2026-12-23")).due(at("2026-12-24T11:30")))
        assertEquals(
            "only of the day it is",
            at("2026-12-24T09:00"),
            on.with(day("2026-12-20")).due(at("2026-12-24T07:00")),
        )
    }

    @Test
    fun `begins tomorrow when the time was past already as it was chosen`() {
        val chosen = at("2026-12-24T15:00")
        val late = on.copy(chosenAt = chosen.toInstant())
        assertEquals(at("2026-12-25T09:00"), late.due(chosen))
        assertEquals(at("2026-12-25T09:00"), late.due(at("2026-12-24T18:00")))
        assertEquals(at("2026-12-24T15:01"), late.copy(time = LocalTime.of(15, 1)).due(chosen))
        assertEquals(
            "chosen in that very minute",
            at("2026-12-25T15:00"),
            late.copy(time = LocalTime.of(15, 0)).due(chosen),
        )
    }

    @Test
    fun `keeps to the clock where the user is`() {
        val told = on.with(day("2026-12-24"))
        val tokyo = ZoneId.of("Asia/Tokyo")
        assertEquals(at("2026-12-25T09:00", tokyo), told.due(at("2026-12-24T22:00", tokyo)))
        assertEquals(at("2026-12-24T09:00", tokyo), on.due(at("2026-12-24T17:00", tokyo)))
    }

    @Test
    fun `a flight across the date line brings no day twice`() {
        val auckland = on.with(day("2026-12-22")).with(day("2026-12-23")).with(day("2026-12-24"))
        val honolulu = ZoneId.of("Pacific/Honolulu")
        assertEquals(at("2026-12-25T09:00", honolulu), auckland.due(at("2026-12-23T12:00", honolulu)))
    }

    @Test
    fun `a clock that was wrong for a while silences nothing`() {
        val told = on.with(day("2026-12-23")).with(day("2099-01-01"))
        assertEquals(at("2026-12-24T09:00"), told.due(at("2026-12-23T12:00")))
        val chosenAhead = on.copy(chosenAt = at("2099-01-01T12:00").toInstant())
        assertEquals(at("2026-12-24T09:00"), chosenAhead.due(at("2026-12-24T08:00")))
    }

    @Test
    fun `a clock that is set back brings no day twice`() {
        val told = on.with(day("2026-12-24")).with(day("2026-12-30"))
        assertEquals(at("2026-12-25T09:00"), told.due(at("2026-12-24T10:00")))
    }

    @Test
    fun `remembers a week of days`() {
        val told = (1..9L).fold(on) { reminder, days -> reminder.with(day("2026-12-01").plusDays(days)) }
        assertEquals((9 downTo 3L).map { day("2026-12-01").plusDays(it) }, told.done)
        assertEquals("the same day once", told.done, told.with(day("2026-12-10")).done)
    }

    @Test
    fun `an hour that summer time skips is made up for, one that comes twice counts once`() {
        val night = on.copy(time = LocalTime.of(2, 30))
        assertEquals(at("2027-03-28T03:30"), night.due(at("2027-03-28T01:00")))
        val first = checkNotNull(night.due(at("2026-10-25T01:00")))
        assertEquals(at("2026-10-25T02:30"), first)
        val second = night.copy(chosenAt = at("2026-10-01T00:00").toInstant()).with(day("2026-10-25"))
        assertEquals(at("2026-10-26T02:30"), second.due(first.plusHours(1)))
    }

    @Test
    fun `29 February is a day like any other`() {
        val told = on.copy(chosenAt = at("2028-02-01T12:00").toInstant()).with(day("2028-02-28"))
        assertEquals(at("2028-02-29T09:00"), told.due(at("2028-02-28T12:00")))
        assertEquals(at("2028-03-01T09:00"), told.with(day("2028-02-29")).due(at("2028-02-29T12:00")))
    }
}
