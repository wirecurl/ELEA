package elea.android.memories

import androidx.compose.runtime.Stable
import androidx.compose.runtime.staticCompositionLocalOf
import elea.core.SessionState
import elea.store.Memory
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZonedDateTime

/** Keeps the [reminder] of the [user] with an id. */
internal interface ReminderStore {
    var user: String?
    var reminder: Reminder
}

/** What the user sees of it outside the app. */
internal interface MemoryNotice {
    /** Tells of the [memories] of a [day], the latest year first. */
    suspend fun show(
        day: LocalDate,
        memories: List<Memory>,
    )

    fun withdraw()
}

/**
 * Tells the user once a day of its memories, if they want that. [alarm] has [ring] called at a moment, or no longer.
 * [memories] finds those of a day, null when nobody is signed in. To be used from the main thread.
 */
@Stable
internal class Reminders(
    private val store: ReminderStore,
    private val alarm: (Instant?) -> Unit,
    private val notice: MemoryNotice,
    private val memories: suspend (LocalDate) -> List<Memory>?,
    private val now: () -> ZonedDateTime = ZonedDateTime::now,
) {
    private val mutableState = MutableStateFlow(store.reminder)
    val state: StateFlow<Reminder> = mutableState.asStateFlow()

    /** Follows [session] for as long as it runs: what one user chose is nothing to the next one. */
    suspend fun follow(session: Flow<SessionState>) =
        session.collect {
            when (it) {
                SessionState.Starting -> {}

                SessionState.SignedOut -> {
                    startOver(user = null)
                }

                is SessionState.Expired -> {
                    notice.withdraw()
                }

                is SessionState.SignedIn -> {
                    if (store.user == it.me.id) schedule() else startOver(it.me.id)
                }
            }
        }

    private fun startOver(user: String?) {
        notice.withdraw()
        store.user = user
        change(Reminder())
    }

    fun turn(on: Boolean) {
        if (!on) notice.withdraw()
        change(state.value.copy(isOn = on, chosenAt = now().toInstant(), isAnswered = true))
    }

    fun choose(time: LocalTime) = change(state.value.copy(time = time, chosenAt = now().toInstant()))

    fun decline() = change(state.value.copy(isAnswered = true))

    /** The user opened a memory of the [day]. */
    fun opened(day: LocalDate) {
        if (day != now().toLocalDate()) return
        notice.withdraw()
        change(state.value.with(done = day))
    }

    /** Asks for the next alarm, which Android forgets when it starts anew and which another time zone moves. */
    fun schedule() = alarm(state.value.due(now())?.toInstant())

    /** Tells of the day if it is time, and only then: the clock may have been set since the alarm was. */
    suspend fun ring() {
        val now = now()
        val due = state.value.due(now)
        if (due == null || due > now) return schedule()
        val day = now.toLocalDate()
        // Before anything that may fail or be cut off: rather no notification than a second one.
        change(state.value.with(done = day))
        val found = memories(day)
        // What an earlier day had to tell is old by now.
        if (found.isNullOrEmpty() || !state.value.isOn) notice.withdraw() else notice.show(day, found)
    }

    private fun change(reminder: Reminder) {
        store.reminder = reminder
        mutableState.value = reminder
        schedule()
    }
}

internal val LocalReminders = staticCompositionLocalOf<Reminders> { error("only for who is signed in") }
