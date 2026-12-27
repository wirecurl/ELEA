package elea.android.hidden

import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.currentTime
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds

@OptIn(ExperimentalCoroutinesApi::class)
class IdleWatchTest {
    private val scope = TestScope()
    private var slept = 0.seconds
    private var kept = 0
    private var idle = 0
    private val watch =
        IdleWatch({ scope.currentTime.milliseconds + slept }, keepOpen = { kept++ }, onIdle = { idle++ })

    @Test
    fun `closes once nobody has touched it for five minutes`() =
        scope.runTest {
            backgroundScope.launchWatch()
            advanceTimeBy(IDLE_LOCK - 1.seconds)
            assertEquals(0, idle)
            advanceTimeBy(10.seconds)
            assertEquals(1, idle)
        }

    @Test
    fun `a touch starts the time anew`() =
        scope.runTest {
            backgroundScope.launchWatch()
            advanceTimeBy(4.minutes)
            watch.touched()
            advanceTimeBy(4.minutes)
            assertEquals(0, idle)
            advanceTimeBy(1.minutes + 10.seconds)
            assertEquals(1, idle)
        }

    @Test
    fun `tells the server of touches only now and then`() =
        scope.runTest {
            repeat(29) {
                advanceTimeBy(1.seconds)
                watch.touched()
            }
            assertEquals(0, kept)
            advanceTimeBy(1.seconds)
            watch.touched()
            watch.touched()
            assertEquals(1, kept)
        }

    @Test
    fun `the first touch after the phone slept for long does not keep it open`() =
        scope.runTest {
            slept = 1.hours
            watch.touched()
            assertEquals(1, idle)
            assertEquals(0, kept)
        }

    private fun CoroutineScope.launchWatch() = launch { watch.run() }
}
