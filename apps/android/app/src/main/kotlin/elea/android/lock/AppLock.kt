package elea.android.lock

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import elea.core.SessionState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.launch
import kotlin.time.Duration
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds

/** How long the app may be away before it locks; [key] is what is stored. */
internal enum class LockDelay(
    val key: String,
    val time: Duration,
) {
    AT_ONCE("at_once", Duration.ZERO),
    ONE_MINUTE("1_minute", 1.minutes),
    FIVE_MINUTES("5_minutes", 5.minutes),
    FIFTEEN_MINUTES("15_minutes", 15.minutes),
}

/** What the user chose. A minute is enough to share a photo or to copy a code from a message. */
internal data class LockChoice(
    val isOn: Boolean = false,
    val delay: LockDelay = LockDelay.ONE_MINUTE,
)

internal interface LockStore {
    var choice: LockChoice
}

/** How long a turn of the screen or a question of Android's may hide the app without it having been away. */
private val MOMENT = 5.seconds

/**
 * Locks the app against whoever has the unlocked phone in hand. It starts locked and locks again when none of its pages
 * was on the screen for the chosen time by [clock], which nobody can set. [phone] opens it. To be used from the main
 * thread.
 */
@Stable
internal class AppLock(
    private val store: LockStore,
    private val phone: PhoneLock,
    private val scope: CoroutineScope,
    private val clock: () -> Duration,
) {
    private class Trip(
        val since: Duration,
        val isMoment: Boolean,
    )

    private val _choice = MutableStateFlow(store.choice)
    val choice: StateFlow<LockChoice> = _choice.asStateFlow()

    var isLocked by mutableStateOf(choice.value.isOn)
        private set

    /** Whether Android is asking the user right now. */
    var isAsking by mutableStateOf(false)
        private set

    /** Why Android could not ask, in its own words. */
    var problem by mutableStateOf<String?>(null)
        private set

    /** Whether the phone has what opens it. Without that nothing is asked for, and the app says so. */
    val holds: Boolean get() = phone.isSet

    private var isShown = false
    private var trip: Trip? = null

    /** Whether the page that says it is locked is still to ask by itself, which it does once each time. */
    private var isToAsk = true

    /** A page of the app comes on the screen, and none was before. */
    fun shown() {
        isShown = true
        val trip = trip ?: return
        this.trip = null
        val away = clock() - trip.since
        if (trip.isMoment && away < MOMENT) return
        isToAsk = true
        if (choice.value.isOn && away >= choice.value.delay.time) isLocked = true
    }

    /** The last page of the app left the screen, or [is only turned][isTurned]. */
    fun hidden(isTurned: Boolean) {
        isShown = false
        // On Android 10 the question for the PIN is a page of its own over the app.
        trip = Trip(clock(), isMoment = isTurned || isAsking)
    }

    /** Follows [session] for as long as it runs: whoever has just signed in has shown who they are. */
    suspend fun follow(session: Flow<SessionState>) {
        var before: SessionState = SessionState.Starting
        session.collect {
            val isOut = before is SessionState.SignedOut || before is SessionState.Expired
            if (it is SessionState.SignedIn && isOut) open()
            before = it
        }
    }

    /** Asks for the finger without having been told to, unless the user has just refused. */
    fun unlockByItself() {
        if (isLocked && isToAsk && phone.isSet) unlock()
    }

    fun unlock() {
        // Whoever took the lock away from the phone knew how to open it.
        if (phone.isSet) ask(Question.OPEN) {} else open()
    }

    /** Turns it on or off once the user has shown that they can open it. */
    fun turn(on: Boolean) {
        if (phone.isSet) {
            ask(if (on) Question.TURN_ON else Question.TURN_OFF) { choose(choice.value.copy(isOn = on)) }
        } else if (!on) {
            choose(choice.value.copy(isOn = false))
        }
    }

    fun choose(delay: LockDelay) = choose(choice.value.copy(delay = delay))

    private fun choose(choice: LockChoice) {
        store.choice = choice
        _choice.value = choice
    }

    private fun ask(
        question: Question,
        onYes: () -> Unit,
    ) {
        if (isAsking) return
        isAsking = true
        isToAsk = false
        problem = null
        scope.launch {
            val answer =
                try {
                    phone.ask(question)
                } finally {
                    isAsking = false
                }
            when (answer) {
                Answer.Yes -> {
                    // It may have locked during a question for something else.
                    open()
                    onYes()
                }

                is Answer.No -> {
                    problem = answer.problem
                }

                Answer.Interrupted -> {
                    isToAsk = true
                }
            }
            // The user was there to answer.
            if (answer != Answer.Interrupted) stay()
        }
    }

    private fun open() {
        isLocked = false
        problem = null
        stay()
    }

    private fun stay() {
        if (!isShown) trip = Trip(clock(), isMoment = true)
    }
}
