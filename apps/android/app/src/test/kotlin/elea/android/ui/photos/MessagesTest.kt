package elea.android.ui.photos

import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.LifecycleRegistry
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class MessagesTest {
    private val test = TestScope()
    private val messages = Channel<String>(Channel.UNLIMITED)
    private val begun = mutableListOf<String>()
    private val seen = mutableListOf<String>()

    private val owner =
        object : LifecycleOwner {
            override val lifecycle = LifecycleRegistry.createUnsafe(this)
        }

    @Before
    fun setUp() = Dispatchers.setMain(StandardTestDispatcher(test.testScheduler))

    @After
    fun tearDown() = Dispatchers.resetMain()

    private fun TestScope.show(state: Lifecycle.State) {
        owner.lifecycle.currentState = state
        backgroundScope.launch {
            messages.receiveAsFlow().showEach(owner.lifecycle) {
                begun += it
                delay(SHOWN)
                seen += it
            }
        }
        runCurrent()
    }

    private fun TestScope.become(state: Lifecycle.State) {
        owner.lifecycle.currentState = state
        runCurrent()
    }

    @Test
    fun `waits until the app can be seen`() =
        test.runTest {
            show(Lifecycle.State.CREATED)
            messages.send("a")
            messages.send("b")
            advanceTimeBy(10 * SHOWN)
            assertEquals(emptyList<String>(), begun)

            become(Lifecycle.State.STARTED)
            advanceTimeBy(2 * SHOWN + 1)
            assertEquals(listOf("a", "b"), seen)
        }

    @Test
    fun `shows again what was cut short, once`() =
        test.runTest {
            show(Lifecycle.State.STARTED)
            messages.send("a")
            advanceTimeBy(SHOWN / 2)
            become(Lifecycle.State.CREATED)
            messages.send("b")
            advanceTimeBy(10 * SHOWN)
            assertEquals(emptyList<String>(), seen)

            become(Lifecycle.State.STARTED)
            advanceTimeBy(3 * SHOWN)
            become(Lifecycle.State.CREATED)
            become(Lifecycle.State.STARTED)
            advanceTimeBy(3 * SHOWN)
            assertEquals(listOf("a", "b"), seen)
            assertEquals(listOf("a", "a", "b"), begun)
        }

    @Test
    fun `offers one thing at a time, and not for ever`() =
        test.runTest {
            val host = SnackbarHostState()
            val first = async { host.offer("hidden", "undo") }
            runCurrent()
            assertEquals("hidden", host.currentSnackbarData?.visuals?.message)
            assertEquals(SnackbarDuration.Long, host.currentSnackbarData?.visuals?.duration)

            val second = async { host.offer("shown", "undo") }
            runCurrent()
            assertFalse(first.await())
            assertEquals("shown", host.currentSnackbarData?.visuals?.message)
            host.currentSnackbarData?.performAction()
            assertTrue(second.await())
        }

    private companion object {
        const val SHOWN = 4_000L
    }
}
