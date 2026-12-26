package elea.android.lock

import elea.core.ApiClient
import elea.core.Me
import elea.core.SessionState
import elea.core.SignedInDevice
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.time.Duration
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds

@OptIn(ExperimentalCoroutinesApi::class)
class AppLockTest {
    private var now = 3.hours
    private val scope = TestScope(UnconfinedTestDispatcher())
    private val store =
        object : LockStore {
            override var choice = LockChoice(isOn = true)
        }
    private val phone =
        object : PhoneLock {
            override var isSet = true
            val asked = mutableListOf<Question>()
            var answer = CompletableDeferred<Answer>()

            override suspend fun ask(question: Question): Answer {
                asked += question
                answer = CompletableDeferred()
                return answer.await()
            }
        }
    private var lock = started()

    /** As a new process has it, which knows only what was stored. */
    private fun started() = AppLock(store, phone, scope.backgroundScope) { now }

    /** As the page that says it is locked does when it comes on the screen. */
    private fun resume() = lock.unlockByItself()

    private fun open() {
        lock.shown()
        resume()
        phone.answer.complete(Answer.Yes)
        assertFalse(lock.isLocked)
        phone.asked.clear()
    }

    private fun leave(
        time: Duration,
        isTurned: Boolean = false,
    ) {
        lock.hidden(isTurned)
        now += time
        lock.shown()
    }

    private fun signedIn(id: String) =
        SessionState.SignedIn(
            ApiClient(OkHttpClient(), "https://photos.example.com".toHttpUrl(), token = null),
            Me(id, id, id, isAdmin = false, personalLibraryId = "personal"),
            SignedInDevice("device", "Phone"),
        )

    @Test
    fun `it is off until somebody turns it on`() {
        assertEquals(LockChoice(isOn = false, LockDelay.ONE_MINUTE), LockChoice())
        store.choice = LockChoice()
        lock = started()
        lock.shown()
        leave(1.hours)
        assertFalse(lock.isLocked)
    }

    @Test
    fun `it starts locked, asks once by itself and opens`() {
        lock.shown()
        assertTrue(lock.isLocked)
        resume()
        resume()
        assertEquals(listOf(Question.OPEN), phone.asked)
        assertTrue(lock.isAsking)
        phone.answer.complete(Answer.Yes)
        assertFalse(lock.isLocked)
        assertFalse(lock.isAsking)
    }

    @Test
    fun `a new process is locked however short the app was away`() {
        open()
        lock.hidden(isTurned = false)
        lock = started()
        lock.shown()
        assertTrue(lock.isLocked)
    }

    @Test
    fun `it locks from the very end of the time on`() {
        for (delay in LockDelay.entries.filter { it != LockDelay.AT_ONCE }) {
            open()
            lock.choose(delay)
            leave(delay.time - 1.milliseconds)
            assertFalse(delay.key, lock.isLocked)
            leave(delay.time)
            assertTrue(delay.key, lock.isLocked)
        }
    }

    @Test
    fun `at once is at once`() {
        open()
        lock.choose(LockDelay.AT_ONCE)
        leave(Duration.ZERO)
        assertTrue(lock.isLocked)
    }

    @Test
    fun `each time away counts for itself`() {
        open()
        repeat(5) { leave(40.seconds) }
        assertFalse(lock.isLocked)
    }

    @Test
    fun `the time that is chosen holds from the next time away on`() {
        open()
        lock.choose(LockDelay.FIVE_MINUTES)
        leave(4.minutes)
        assertFalse(lock.isLocked)
        assertEquals(LockChoice(isOn = true, LockDelay.FIVE_MINUTES), store.choice)
    }

    @Test
    fun `turning the screen is not away`() {
        open()
        lock.choose(LockDelay.AT_ONCE)
        leave(2.seconds, isTurned = true)
        assertFalse(lock.isLocked)
    }

    @Test
    fun `a turn that does not come back counts as away`() {
        open()
        leave(2.minutes, isTurned = true)
        assertTrue(lock.isLocked)
        resume()
        assertEquals(1, phone.asked.size)
    }

    @Test
    fun `a turn while Android asks neither asks again nor calls it off`() {
        lock.shown()
        resume()
        leave(1.seconds, isTurned = true)
        resume()
        assertEquals(1, phone.asked.size)
        phone.answer.complete(Answer.Yes)
        assertFalse(lock.isLocked)
    }

    @Test
    fun `called off it stays locked and asks only when told to`() {
        lock.shown()
        resume()
        phone.answer.complete(Answer.No())
        assertTrue(lock.isLocked)
        assertNull(lock.problem)
        resume()
        leave(1.seconds, isTurned = true)
        resume()
        assertEquals(1, phone.asked.size)
        lock.unlock()
        assertEquals(2, phone.asked.size)
    }

    @Test
    fun `called off it asks again by itself the next time`() {
        lock.shown()
        resume()
        phone.answer.complete(Answer.No())
        leave(10.seconds)
        resume()
        assertEquals(2, phone.asked.size)
    }

    @Test
    fun `it says why Android does not ask, until it is asked again`() {
        lock.shown()
        resume()
        phone.answer.complete(Answer.No("Too many attempts."))
        assertTrue(lock.isLocked)
        assertEquals("Too many attempts.", lock.problem)
        lock.unlock()
        assertNull(lock.problem)
    }

    @Test
    fun `left while Android asks it stays locked and asks again on the way back`() {
        lock.shown()
        resume()
        lock.hidden(isTurned = false)
        phone.answer.complete(Answer.Interrupted)
        now += 1.seconds
        lock.shown()
        assertTrue(lock.isLocked)
        resume()
        assertEquals(2, phone.asked.size)
    }

    @Test
    fun `a question that is a page of its own does not lock behind itself`() {
        lock.shown()
        lock.choose(LockDelay.AT_ONCE)
        resume()
        lock.hidden(isTurned = false)
        now += 30.seconds
        phone.answer.complete(Answer.Yes)
        now += 1.seconds
        lock.shown()
        assertFalse(lock.isLocked)
        leave(Duration.ZERO)
        assertTrue(lock.isLocked)
    }

    @Test
    fun `whoever leaves right after opening it is away after a moment`() {
        lock.shown()
        lock.choose(LockDelay.AT_ONCE)
        resume()
        lock.hidden(isTurned = false)
        phone.answer.complete(Answer.Yes)
        now += 5.seconds
        lock.shown()
        assertTrue(lock.isLocked)
        resume()
        assertEquals(2, phone.asked.size)
    }

    @Test
    fun `turning it on and off asks first`() {
        store.choice = LockChoice()
        lock = started()
        lock.shown()
        lock.turn(on = true)
        assertFalse(store.choice.isOn)
        phone.answer.complete(Answer.Yes)
        assertTrue(store.choice.isOn)
        assertTrue(lock.choice.value.isOn)
        assertFalse(lock.isLocked)
        lock.turn(on = false)
        phone.answer.complete(Answer.No())
        assertTrue(store.choice.isOn)
        lock.turn(on = false)
        phone.answer.complete(Answer.Yes)
        assertFalse(store.choice.isOn)
        assertEquals(listOf(Question.TURN_ON, Question.TURN_OFF, Question.TURN_OFF), phone.asked)
    }

    @Test
    fun `whoever takes long to turn it off is not locked out by it`() {
        store.choice = LockChoice(isOn = true, LockDelay.AT_ONCE)
        lock = started()
        open()
        lock.turn(false)
        leave(10.seconds)
        assertTrue(lock.isLocked)
        phone.answer.complete(Answer.Yes)
        assertFalse(lock.isLocked)
        assertFalse(lock.choice.value.isOn)
    }

    @Test
    fun `there is one question at a time`() {
        open()
        lock.turn(on = false)
        lock.turn(on = false)
        lock.unlock()
        assertEquals(listOf(Question.TURN_OFF), phone.asked)
    }

    @Test
    fun `without a screen lock it cannot be turned on`() {
        store.choice = LockChoice()
        lock = started()
        phone.isSet = false
        lock.turn(on = true)
        assertFalse(store.choice.isOn)
        assertTrue(phone.asked.isEmpty())
    }

    @Test
    fun `without a screen lock it opens, but only when told to, and can be turned off`() {
        phone.isSet = false
        lock.shown()
        resume()
        assertTrue(lock.isLocked)
        assertFalse(lock.holds)
        lock.unlock()
        assertFalse(lock.isLocked)
        assertTrue(store.choice.isOn)
        leave(1.minutes)
        assertTrue(lock.isLocked)
        phone.isSet = true
        resume()
        assertEquals(listOf(Question.OPEN), phone.asked)
        phone.answer.complete(Answer.Yes)
        phone.isSet = false
        lock.turn(on = false)
        assertFalse(store.choice.isOn)
    }

    @Test
    fun `signing in opens it, also in the browser`() =
        runTest {
            lock.shown()
            lock.choose(LockDelay.AT_ONCE)
            lock.hidden(isTurned = false)
            now += 2.minutes
            lock.follow(flowOf(SessionState.Starting, SessionState.SignedOut, signedIn("anna")))
            now += 1.seconds
            lock.shown()
            assertFalse(lock.isLocked)
        }

    @Test
    fun `being signed in from the start does not open it`() =
        runTest {
            lock.shown()
            lock.follow(flowOf(SessionState.Starting, signedIn("anna"), signedIn("anna")))
            assertTrue(lock.isLocked)
        }
}
