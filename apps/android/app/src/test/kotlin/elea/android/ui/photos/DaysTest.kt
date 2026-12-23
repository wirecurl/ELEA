package elea.android.ui.photos

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.toList
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZonedDateTime
import java.time.temporal.ChronoUnit

@OptIn(ExperimentalCoroutinesApi::class)
class DaysTest {
    private val changes = MutableSharedFlow<Unit>()
    private var zone = ZoneId.of("Europe/Berlin")
    private var start = LocalDateTime.of(2026, 12, 23, 23, 59, 59).atZone(zone)

    private fun TestScope.now(): ZonedDateTime = start.plus(currentTime, ChronoUnit.MILLIS).withZoneSameInstant(zone)

    private fun TestScope.follow(): List<LocalDate> {
        val seen = mutableListOf<LocalDate>()
        backgroundScope.launch(UnconfinedTestDispatcher(testScheduler)) { days(changes) { now() }.toList(seen) }
        return seen
    }

    private fun hours(count: Int) = count * 60 * 60 * 1000L

    @Test
    fun `another day begins at midnight, and the next one a day later`() =
        runTest {
            val seen = follow()
            assertEquals(listOf(LocalDate.of(2026, 12, 23)), seen)
            advanceTimeBy(999)
            assertEquals(1, seen.size)
            advanceTimeBy(3)
            assertEquals(listOf(LocalDate.of(2026, 12, 23), LocalDate.of(2026, 12, 24)), seen)
            advanceTimeBy(hours(24))
            assertEquals(LocalDate.of(2026, 12, 25), seen.last())
        }

    @Test
    fun `a day of 25 hours ends when they are over`() =
        runTest {
            start = LocalDateTime.of(2026, 10, 25, 0, 0).atZone(zone)
            val seen = follow()
            advanceTimeBy(hours(25))
            assertEquals(1, seen.size)
            advanceTimeBy(2)
            assertEquals(LocalDate.of(2026, 10, 26), seen.last())
        }

    @Test
    fun `follows the clock and the time zone`() =
        runTest {
            val seen = follow()
            zone = ZoneId.of("Asia/Tokyo")
            changes.emit(Unit)
            runCurrent()
            assertEquals("it is tomorrow there", LocalDate.of(2026, 12, 24), seen.last())

            start = start.minusYears(1)
            changes.emit(Unit)
            runCurrent()
            assertEquals(LocalDate.of(2025, 12, 24), seen.last())

            changes.emit(Unit)
            runCurrent()
            assertEquals("the same day is no news", 3, seen.size)
        }

    @Test
    fun `who comes back after a night finds the day it is`() =
        runTest {
            assertEquals(listOf(LocalDate.of(2026, 12, 23)), follow())
            start = start.plusHours(9)
            assertEquals(listOf(LocalDate.of(2026, 12, 24)), follow())
        }
}
