package elea.android.ui.photos.edit

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class WidenTest {
    private var isHeld by mutableStateOf(false)
    private var done = 0

    private fun TestScope.tell() {
        Snapshot.sendApplyNotifications()
        runCurrent()
    }

    @Test
    fun `it is done at once while nothing is held`() =
        runTest {
            onceLetGo({ isHeld }) { done += 1 }
            assertEquals(1, done)
        }

    @Test
    fun `it waits until what is held is let go of`() =
        runTest {
            isHeld = true
            launch { onceLetGo({ isHeld }) { done += 1 } }
            tell()
            assertEquals(0, done)

            isHeld = false
            Snapshot.sendApplyNotifications()
            isHeld = true
            tell()
            assertEquals("held again before it had its turn", 0, done)

            isHeld = false
            tell()
            assertEquals("and only once", 1, done)
            isHeld = true
            tell()
            assertEquals(1, done)
        }
}
