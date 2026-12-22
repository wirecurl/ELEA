package elea.backup

import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.plus
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SharedRunTest {
    @Test
    fun `overlapping callers share one run`() =
        runTest {
            val gate = CompletableDeferred<Int>()
            var started = 0
            val shared =
                SharedRun(backgroundScope) {
                    started++
                    gate.await()
                }
            val first = async { shared.join() }
            val second = async { shared.join() }
            runCurrent()
            gate.complete(7)

            assertEquals(7 to 7, first.await() to second.await())
            assertEquals(1, started)
            shared.join()
            assertEquals("a later caller gets a run of its own", 2, started)
        }

    @Test
    fun `goes on until the last one leaves`() =
        runTest {
            var cancelled = false
            val shared =
                SharedRun(backgroundScope) {
                    try {
                        awaitCancellation()
                    } finally {
                        cancelled = true
                    }
                }
            val first = launch { shared.join() }
            val second = launch { shared.join() }
            runCurrent()

            first.cancelAndJoin()
            runCurrent()
            assertFalse(cancelled)
            second.cancelAndJoin()
            runCurrent()
            assertTrue(cancelled)
        }

    @Test
    fun `a new run waits until a cancelled one has let go`() =
        runTest {
            val letGo = CompletableDeferred<Unit>()
            val log = mutableListOf<String>()
            val shared =
                SharedRun(backgroundScope) {
                    log += "start"
                    try {
                        if (log.size == 1) awaitCancellation()
                    } catch (e: CancellationException) {
                        // Like a blocking read, which does not end when it is cancelled.
                        kotlinx.coroutines.withContext(kotlinx.coroutines.NonCancellable) { letGo.await() }
                        log += "end"
                        throw e
                    }
                }
            launch { shared.join() }.also { runCurrent() }.cancelAndJoin()
            val next = launch { shared.join() }
            runCurrent()
            assertEquals(listOf("start"), log)

            letGo.complete(Unit)
            next.join()
            assertEquals(listOf("start", "end", "start"), log)
        }

    @Test
    fun `everyone learns of a failure, and the next run is not held up by it`() =
        runTest {
            var fail = true
            val shared = SharedRun(backgroundScope + SupervisorJob()) { if (fail) error("broken") else 1 }

            assertTrue(runCatching { shared.join() }.exceptionOrNull() is IllegalStateException)
            fail = false
            assertEquals(1, shared.join())
        }
}
