package elea.android.ui.photos.edit

import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import elea.core.PhotoSize
import elea.core.Place
import elea.engine.Balance
import elea.engine.Chosen
import elea.engine.PhotoDraft
import elea.engine.Picked
import elea.engine.Setting
import elea.engine.Unpicked
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PhotoPickerTest {
    private val state =
        EditorState(Step(PhotoDraft(PhotoSize(4000, 3000)))).also { it.stage = Rect(0f, 0f, 400f, 300f) }
    private val picker = PhotoPicker(state::balance)
    private val reach = MaskReach(handle = 28f, line = 20f, gap = 32f)
    private val found = Chosen(Balance(-32.0, 4.0))

    private fun tap(at: Offset) = picker.tap(at, StageMap(state.draft, state.placement), reach)

    private fun TestScope.settle() {
        Snapshot.sendApplyNotifications()
        runCurrent()
    }

    private fun TestScope.follow(find: suspend (Place) -> Picked<Balance>?) {
        backgroundScope.launch { picker.follow(find) }
        settle()
    }

    @Test
    fun `a tap sets both numbers in one step and is the last one`() =
        runTest {
            val asked = mutableListOf<Place>()
            follow {
                asked += it
                found
            }
            assertFalse("a tap is one of the photo", tap(Offset(100f, 200f)))
            picker.turn(true)
            assertTrue(tap(Offset(100f, 200f)))
            settle()
            assertEquals(1, asked.size)
            assertEquals(0.25, asked[0].x, 1e-6)
            assertEquals(0.5, asked[0].y, 1e-6)
            assertEquals(-32.0, state.colour[Setting.TEMPERATURE], 0.0)
            assertEquals(4.0, state.colour[Setting.TINT], 0.0)
            assertFalse(picker.isOn)
            state.undo()
            assertFalse(state.canUndo)
        }

    @Test
    fun `it says why nothing came of a tap and waits for another one`() =
        runTest {
            val answers = ArrayDeque(listOf(Unpicked.TOO_DARK, Unpicked.TOO_DARK, null, found))
            follow { answers.removeFirst() }
            picker.turn(true)
            repeat(3) {
                tap(Offset(100f, 200f))
                settle()
                assertEquals(Unpicked.TOO_DARK, picker.unpicked)
                assertTrue(picker.isOn && !state.isChanged)
            }
            tap(Offset(100f, 200f))
            settle()
            assertTrue(state.isChanged && !picker.isOn)
            assertNull(picker.unpicked)
        }

    @Test
    fun `beside the photo there is nothing to find`() =
        runTest {
            state.change(state.draft.turned(1))
            follow { error("asked for $it") }
            picker.turn(true)
            assertTrue("it is none for the zoom either", tap(Offset(10f, 150f)))
            settle()
            assertTrue(picker.isOn)
        }

    @Test
    fun `what is found once it is off changes nothing`() =
        runTest {
            val answer = CompletableDeferred<Picked<Balance>>()
            follow { answer.await() }
            picker.turn(true)
            tap(Offset(100f, 200f))
            settle()
            picker.turn(false)
            answer.complete(found)
            settle()
            assertFalse(state.isChanged)
        }
}
