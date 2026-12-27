package elea.android.hidden

import elea.core.ApiException
import elea.core.Problem
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.UnknownHostException

@OptIn(kotlinx.coroutines.ExperimentalCoroutinesApi::class)
class HiddenGateTest {
    private val work = CoroutineScope(SupervisorJob() + UnconfinedTestDispatcher())

    private class Door : HiddenDoor {
        var isOpen = false
        var key: String? = null
        private var made = 0

        /** What the server answers next instead of what was asked for. */
        var failure: ApiException? = null

        /** Holds back the answer to the password until it completes. */
        var answers: CompletableDeferred<Unit>? = null

        private fun answer() {
            failure?.let {
                failure = null
                throw it
            }
        }

        override suspend fun openWithPassword(password: String) {
            answers?.await()
            answer()
            if (password != PASSWORD) throw refused("wrong_password")
            isOpen = true
        }

        override suspend fun openWithKey(key: String) {
            answer()
            if (key != this.key) throw refused("wrong_key")
            isOpen = true
        }

        override suspend fun newKey(): String {
            answer()
            return "key ${++made}".also { key = it }
        }

        override suspend fun forgetKey() {
            answer()
            key = null
        }

        override fun close() {
            isOpen = false
        }
    }

    private class Phone : FingerKeeper {
        override var isPossible = true
        var kept: Pair<String, String>? = null
        var asked = 0

        /** What comes of the next question instead of the finger. */
        var refusal: Finger<Nothing>? = null

        private fun <T> ask(shown: () -> T): Finger<T> {
            asked++
            return refusal?.also { refusal = null } ?: Finger.Shown(shown())
        }

        override fun holds(user: String) = kept?.first == user

        override suspend fun keep(
            user: String,
            secret: String,
        ): Finger<Unit> = ask { kept = user to secret }

        override suspend fun open(user: String): Finger<String> = ask { checkNotNull(kept).second }

        override fun forget() {
            kept = null
        }
    }

    private val door = Door()
    private val phone = Phone()

    /** As the page has it that was just opened. */
    private fun gate(user: String = ANNA) = HiddenGate(door, phone, user, work)

    private fun withFinger() {
        gate().unlockWithPassword(PASSWORD, remember = true)
        assertTrue(phone.holds(ANNA))
        door.close()
        phone.asked = 0
    }

    @Test
    fun `the password opens it and leaves the finger out unless it is wanted`() {
        val gate = gate()
        gate.unlockWithPassword(PASSWORD, remember = false)
        assertTrue(door.isOpen)
        assertFalse(gate.hasFinger)
        assertNull(door.key)
        assertEquals(0, phone.asked)
    }

    @Test
    fun `a wrong password opens nothing and keeps nothing`() {
        val gate = gate()
        gate.unlockWithPassword("guess", remember = true)
        assertFalse(door.isOpen)
        assertEquals(GateProblem.WrongPassword, gate.problem)
        assertNull(phone.kept)
        gate.forgetProblem()
        assertNull(gate.problem)
        assertFalse(gate.isBusy)
    }

    @Test
    fun `without the server it says so and stays closed`() {
        val gate = gate()
        door.failure = offline()
        gate.unlockWithPassword(PASSWORD, remember = true)
        assertFalse(door.isOpen)
        assertEquals(GateProblem.OfServer(Problem.Unreachable), gate.problem)
    }

    @Test
    fun `once set up the finger opens it`() {
        withFinger()
        val gate = gate()
        assertTrue(gate.hasFinger)
        gate.askByItself()
        assertTrue(door.isOpen)
        assertEquals(1, phone.asked)
    }

    @Test
    fun `the finger of one user opens nothing for another`() {
        withFinger()
        val gate = gate(user = "ben")
        assertFalse(gate.hasFinger)
        gate.askByItself()
        assertEquals(0, phone.asked)
    }

    @Test
    fun `asks by itself once and then only when told to`() {
        withFinger()
        val gate = gate()
        phone.refusal = Finger.Refused()
        gate.askByItself()
        gate.askByItself()
        assertEquals(1, phone.asked)
        assertNull(gate.problem)
        assertFalse(door.isOpen)
        gate.unlockWithFinger()
        assertTrue(door.isOpen)
    }

    @Test
    fun `asks again by itself after Android took the question away or the user was gone`() {
        withFinger()
        val gate = gate()
        phone.refusal = Finger.Interrupted
        gate.askByItself()
        gate.askByItself()
        assertEquals(2, phone.asked)
        gate.leave()
        assertFalse(door.isOpen)
        gate.askByItself()
        assertEquals(3, phone.asked)
        assertTrue(door.isOpen)
    }

    @Test
    fun `does not ask right after the user has locked it`() {
        val gate = gate()
        gate.unlockWithPassword(PASSWORD, remember = true)
        phone.asked = 0
        gate.lock()
        gate.askByItself()
        assertFalse(door.isOpen)
        assertEquals(0, phone.asked)
    }

    @Test
    fun `says what Android says about the finger`() {
        withFinger()
        val gate = gate()
        phone.refusal = Finger.Refused("Too many attempts")
        gate.unlockWithFinger()
        assertEquals(GateProblem.OfFinger("Too many attempts"), gate.problem)
        assertTrue(gate.hasFinger)
    }

    @Test
    fun `a new finger on the phone leaves the password alone`() {
        withFinger()
        val gate = gate()
        phone.refusal = Finger.Lost
        gate.unlockWithFinger()
        assertFalse(gate.hasFinger)
        assertEquals(GateProblem.FingerLost, gate.problem)
        assertNull(phone.kept)
    }

    @Test
    fun `a key the server no longer takes is given up, but not for a server that is away`() {
        withFinger()
        val gate = gate()
        door.failure = offline()
        gate.unlockWithFinger()
        assertTrue(gate.hasFinger)
        assertEquals(GateProblem.OfServer(Problem.Unreachable), gate.problem)

        door.key = "of another phone"
        gate.unlockWithFinger()
        assertFalse(gate.hasFinger)
        assertEquals(GateProblem.FingerLost, gate.problem)
        assertFalse(door.isOpen)
    }

    @Test
    fun `it is open without the finger when that is called off, and the server forgets the key`() {
        val gate = gate()
        phone.refusal = Finger.Refused()
        gate.unlockWithPassword(PASSWORD, remember = true)
        assertTrue(door.isOpen)
        assertFalse(gate.hasFinger)
        assertNull(gate.setUpProblem)
        assertNull(door.key)
    }

    @Test
    fun `says when the phone cannot keep the key`() {
        val gate = gate()
        gate.unlockWithPassword(PASSWORD, remember = false)
        phone.refusal = Finger.Lost
        gate.setUpFinger()
        assertEquals(GateProblem.NotKept, gate.setUpProblem)
        assertTrue(door.isOpen)
        gate.toldSetUpProblem()
        assertNull(gate.setUpProblem)
    }

    @Test
    fun `says when the server gives no key`() {
        val gate = gate()
        gate.unlockWithPassword(PASSWORD, remember = false)
        door.failure = offline()
        gate.setUpFinger()
        assertEquals(GateProblem.OfServer(Problem.Unreachable), gate.setUpProblem)
        assertNull(gate.problem)
        assertFalse(gate.hasFinger)
    }

    @Test
    fun `no longer wants the finger, here at once and on the server when it can be reached`() {
        withFinger()
        val gate = gate()
        door.failure = offline()
        gate.forgetFinger()
        assertFalse(gate.hasFinger)
        assertNull(phone.kept)
        assertNull(gate.problem)
    }

    @Test
    fun `an answer after the user has left opens nothing`() {
        val gate = gate()
        val answers = CompletableDeferred<Unit>().also { door.answers = it }
        gate.unlockWithPassword(PASSWORD, remember = true)
        assertTrue(gate.isBusy)
        gate.leave()
        answers.complete(Unit)
        assertFalse(door.isOpen)
        assertFalse(gate.isBusy)
        assertNull(phone.kept)
    }

    private companion object {
        const val ANNA = "anna"
        const val PASSWORD = "correct horse"

        fun refused(code: String) = ApiException.Refused(403, code, emptyList(), null, code)

        fun offline() = ApiException.Unreachable(UnknownHostException())
    }
}
