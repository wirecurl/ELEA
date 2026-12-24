package elea.android.memories

import elea.core.ApiClient
import elea.core.Me
import elea.core.SessionState
import elea.core.SignedInDevice
import elea.store.Memory
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneId
import java.time.ZonedDateTime

class RemindersTest {
    private val berlin = ZoneId.of("Europe/Berlin")
    private var now = at("2026-12-24T08:00")
    private var alarm: Instant? = null

    /** The days it told of; null stands for a notification that was withdrawn. */
    private val told = mutableListOf<LocalDate?>()
    private var found: suspend (LocalDate) -> List<Memory>? = { listOf(memoryOf(it)) }

    private val store =
        object : ReminderStore {
            override var user: String? = "anna"
            override var reminder = Reminder(isOn = true)
        }
    private val notice =
        object : MemoryNotice {
            override suspend fun show(
                day: LocalDate,
                memories: List<Memory>,
            ) {
                told += day
            }

            override fun withdraw() {
                told += null
            }
        }
    private var reminders = started()

    /** As a new process has it, which knows only what was stored. */
    private fun started() = Reminders(store, { alarm = it }, notice, { found(it) }, { now })

    private fun at(
        text: String,
        zone: ZoneId = berlin,
    ): ZonedDateTime = LocalDateTime.parse(text).atZone(zone)

    private fun memoryOf(day: LocalDate) = day.minusYears(1).let { Memory(it.year, it, it, count = 1, emptyList()) }

    private fun ringAt(
        text: String,
        zone: ZoneId = berlin,
    ) {
        now = at(text, zone)
        runBlocking { reminders.ring() }
    }

    private val today = LocalDate.of(2026, 12, 24)
    private val tomorrow = at("2026-12-25T09:00").toInstant()

    @Test
    fun `tells once a day and asks for the next one`() {
        ringAt("2026-12-24T09:07")
        assertEquals(listOf(today), told)
        assertEquals(tomorrow, alarm)
        ringAt("2026-12-24T09:08")
        assertEquals("called again, it is quiet", listOf(today), told)
        ringAt("2026-12-25T09:00")
        assertEquals(listOf(today, today.plusDays(1)), told)
    }

    @Test
    fun `tells nothing again after a reboot or when clock or zone change`() {
        ringAt("2026-12-24T09:00")
        reminders = started()
        now = at("2026-12-24T09:30")
        reminders.schedule()
        assertEquals(tomorrow, alarm)

        now = at("2026-12-24T07:00")
        reminders.schedule()
        assertEquals("set back to before the time", tomorrow, alarm)

        val newYork = ZoneId.of("America/New_York")
        now = at("2026-12-24T04:00", newYork)
        reminders.schedule()
        assertEquals(at("2026-12-25T09:00", newYork).toInstant(), alarm)
        ringAt("2026-12-24T09:00", newYork)
        assertEquals(listOf(today), told)
    }

    @Test
    fun `an alarm that a new time zone made too early waits on`() {
        val newYork = ZoneId.of("America/New_York")
        ringAt("2026-12-24T03:00", newYork)
        assertEquals(emptyList<Any>(), told)
        assertEquals(at("2026-12-24T09:00", newYork).toInstant(), alarm)
    }

    @Test
    fun `is silent on a day without memories, also when it gets some later`() {
        ringAt("2026-12-23T09:00")
        found = { emptyList() }
        ringAt("2026-12-24T09:00")
        found = { listOf(memoryOf(it)) }
        reminders = started()
        ringAt("2026-12-24T12:00")
        assertEquals("takes back that of the day before", listOf(today.minusDays(1), null), told)
        assertEquals(tomorrow, alarm)
    }

    @Test
    fun `is silent when nobody is signed in any more`() {
        found = { null }
        ringAt("2026-12-24T09:00")
        assertEquals(listOf(null), told)
    }

    @Test
    fun `is silent about a day whose memories were opened`() {
        reminders.opened(today)
        assertEquals(tomorrow, alarm)
        ringAt("2026-12-24T09:00")
        assertEquals(listOf(null), told)
    }

    @Test
    fun `an opened memory of another day says nothing about today`() {
        reminders.opened(today.minusDays(1))
        ringAt("2026-12-24T09:00")
        assertEquals(listOf(today), told)
    }

    @Test
    fun `counts what was opened also while it is off`() {
        reminders.turn(on = false)
        reminders.opened(today)
        reminders.turn(on = true)
        assertEquals(tomorrow, alarm)
    }

    @Test
    fun `turned off, it asks for no alarm and takes back what it showed`() {
        ringAt("2026-12-24T09:00")
        reminders.turn(on = false)
        assertNull(alarm)
        assertEquals(listOf(today, null), told)
        ringAt("2026-12-25T09:00")
        assertEquals(listOf(today, null), told)
    }

    @Test
    fun `turned off while it looks for memories, it shows none`() =
        runBlocking {
            val looked = CompletableDeferred<List<Memory>>()
            found = { looked.await() }
            now = at("2026-12-24T09:00")
            val ring = launch(Dispatchers.Unconfined, CoroutineStart.UNDISPATCHED) { reminders.ring() }
            reminders.turn(on = false)
            looked.complete(listOf(memoryOf(today)))
            ring.join()
            assertEquals(emptyList<Any>(), told.filterNotNull())
        }

    @Test
    fun `another time of day counts at once if it is still to come`() {
        now = at("2026-12-24T12:00")
        reminders.choose(LocalTime.of(8, 0))
        assertEquals(at("2026-12-25T08:00").toInstant(), alarm)
        reminders.choose(LocalTime.of(20, 0))
        assertEquals(at("2026-12-24T20:00").toInstant(), alarm)
    }

    @Test
    fun `is off at first and offered until the user has answered`() {
        store.reminder = Reminder()
        reminders = started()
        reminders.schedule()
        assertNull(alarm)
        assertFalse(reminders.state.value.isAnswered)
        reminders.decline()
        assertTrue(started().state.value.isAnswered)
        assertFalse(started().state.value.isOn)
    }

    private val address = "https://photos.example.org/".toHttpUrl()

    private fun me(id: String) = Me(id, id, id, isAdmin = false, personalLibraryId = "l")

    private fun signedIn(id: String) =
        SessionState.SignedIn(ApiClient(OkHttpClient(), address, token = null), me(id), SignedInDevice("d", "Phone"))

    private fun follow(vararg states: SessionState) = runBlocking { reminders.follow(flowOf(*states)) }

    @Test
    fun `goes on for the same user after a start`() {
        follow(SessionState.Starting, signedIn("anna"))
        assertTrue(reminders.state.value.isOn)
        assertEquals(at("2026-12-24T09:00").toInstant(), alarm)
        assertEquals(emptyList<Any>(), told)
    }

    @Test
    fun `starts over with who signs out or somebody else`() {
        follow(SessionState.SignedOut)
        assertEquals(Reminder(), store.reminder)
        assertNull(store.user)
        assertNull(alarm)
        assertEquals("takes back what it showed", listOf(null), told)

        store.user = "anna"
        store.reminder = Reminder(isOn = true)
        reminders = started()
        follow(signedIn("ben"))
        assertEquals(Reminder(), store.reminder)
        assertEquals("ben", store.user)
        assertNull(alarm)
    }

    @Test
    fun `keeps what was chosen while the server has signed the phone out`() {
        follow(SessionState.Expired(address, me("anna")))
        assertEquals("shows nothing meanwhile", listOf(null), told)
        follow(signedIn("anna"))
        assertTrue(reminders.state.value.isOn)
    }
}
