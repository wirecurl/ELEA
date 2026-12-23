package elea.android.ui.household

import elea.android.R
import elea.core.ApiException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.withTimeoutOrNull
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.io.IOException
import kotlin.time.Duration.Companion.milliseconds

@OptIn(ExperimentalCoroutinesApi::class)
class DealingsTest {
    private val offline = ApiException.Unreachable(IOException())
    private val done = Outcome.Done(R.string.shared_left)
    private val dealings = Dealings<String>()

    @Before
    fun start() = Dispatchers.setMain(UnconfinedTestDispatcher())

    @After
    fun stop() = Dispatchers.resetMain()

    private fun outcome() = runBlocking { withTimeoutOrNull(50.milliseconds) { dealings.outcomes.first() } }

    @Test
    fun `a question stays until the server did as answered, and only then says so`() {
        val gate = CompletableDeferred<Unit>()
        dealings.ask("leave?")
        dealings.send(done) { gate.await() }
        assertTrue(dealings.busy)
        dealings.dismiss()
        dealings.ask("something else?")
        assertEquals("nothing changes while the server is at it", "leave?", dealings.question)

        gate.complete(Unit)
        assertFalse(dealings.busy)
        assertNull(dealings.question)
        assertEquals(done, outcome())
    }

    @Test
    fun `a question says what went wrong until it is answered anew or dropped`() {
        dealings.ask("leave?")
        dealings.send(done) { throw offline }
        assertEquals("leave?" to offline, dealings.question to dealings.failure)
        assertFalse(dealings.busy)
        assertNull("the question tells it already", outcome())

        dealings.dismiss()
        dealings.ask("leave?")
        assertNull("what went wrong before is of no concern", dealings.failure)
        dealings.send(done) { throw offline }
        dealings.send(done) {}
        assertNull(dealings.failure)
        assertEquals(done, outcome())
    }

    @Test
    fun `what was asked without a question tells of its failure`() {
        dealings.send(done) { throw offline }
        assertNull(dealings.failure)
        assertEquals(Outcome.Failed(offline), outcome())
    }

    @Test
    fun `one request goes out at a time`() {
        val gate = CompletableDeferred<Unit>()
        var sent = 0
        repeat(2) {
            dealings.send {
                sent += 1
                gate.await()
            }
        }
        gate.complete(Unit)
        assertEquals(1, sent)
        assertNull("nothing to say of it", outcome())
    }

    @Test
    fun `what was asked for stays while it cannot be asked for again`() {
        var answer: () -> List<String> = { throw offline }
        val asked = Asked { answer() }
        asked.load()
        assertEquals(null to offline, asked.value to asked.failure)
        answer = { listOf("Ben") }
        asked.load()
        assertEquals(listOf("Ben") to null, asked.value to asked.failure)
        answer = { throw offline }
        asked.load()
        assertEquals(listOf("Ben") to offline, asked.value to asked.failure)
    }
}
