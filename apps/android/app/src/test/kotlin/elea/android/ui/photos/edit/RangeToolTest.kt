package elea.android.ui.photos.edit

import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import elea.core.PhotoSize
import elea.core.Place
import elea.engine.AimedRange
import elea.engine.Colour
import elea.engine.ColourPart
import elea.engine.ColourRange
import elea.engine.PhotoDraft
import elea.engine.RangePart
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
class RangeToolTest {
    private val state =
        EditorState(Step(PhotoDraft(PhotoSize(4000, 3000)))).also { it.stage = Rect(0f, 0f, 400f, 300f) }
    private val ticks = mutableListOf<HapticFeedbackType>()
    private val tool = RangeTool(state, density = 1f, ticks::add)
    private val reach = MaskReach(handle = 28f, line = 20f, gap = 32f)
    private val map get() = StageMap(state.draft, state.placement)
    private val at = Offset(100f, 200f)
    private val sea = listOf(AimedRange(ColourRange.AQUA, 1.0), AimedRange(ColourRange.BLUE, 0.5))

    private fun saturation(range: ColourRange) = state.colour[RangePart(range, ColourPart.SATURATION)]

    private fun TestScope.settle() {
        Snapshot.sendApplyNotifications()
        runCurrent()
    }

    private fun TestScope.follow(find: suspend (Place, Colour) -> List<AimedRange>?) {
        backgroundScope.launch { tool.follow(find) }
        settle()
    }

    private fun TestScope.pull(): Stroke {
        val stroke = checkNotNull(tool.strokeAt(at, map, reach))
        stroke.begin(at)
        settle()
        return stroke
    }

    @Test
    fun `a finger changes what it began on in one step, and its neighbour along with it`() =
        runTest {
            follow { place, _ ->
                assertEquals(0.25, place.x, 1e-6)
                sea
            }
            assertNull("it is off", tool.strokeAt(at, map, reach))
            tool.turn(true)
            val stroke = pull()
            assertEquals(listOf(ColourRange.AQUA, ColourRange.BLUE), tool.aimed)
            stroke.move(at - Offset(30f, 20f), isSure = true)
            stroke.move(at - Offset(0f, 41f), isSure = true)
            assertTrue(tool.isPulling && ticks.isNotEmpty())
            stroke.end()
            assertEquals(21.0, saturation(ColourRange.AQUA), 0.0)
            assertEquals(10.0, saturation(ColourRange.BLUE), 0.0)
            assertTrue("it stays on", tool.isOn && !tool.isPulling)

            tool.part = ColourPart.LUMINANCE
            pull().run {
                move(at + Offset(0f, 1000f), isSure = true)
                end()
            }
            assertEquals(-100.0, state.colour[RangePart(ColourRange.AQUA, ColourPart.LUMINANCE)], 0.0)
            assertEquals(21.0, saturation(ColourRange.AQUA), 0.0)
            state.undo()
            state.undo()
            assertFalse(state.canUndo)
        }

    @Test
    fun `a tap only chooses, also where there is no colour`() =
        runTest {
            val answers = ArrayDeque(listOf(sea, emptyList(), null))
            follow { _, _ -> answers.removeFirst() }
            assertFalse("a tap is one of the photo", tool.tap(at, map, reach))
            tool.turn(true)
            assertTrue(tool.tap(at, map, reach))
            settle()
            assertEquals(ColourRange.AQUA, tool.range)
            tool.tap(at, map, reach)
            settle()
            assertEquals(emptyList<ColourRange>(), tool.aimed)
            assertEquals(ColourRange.AQUA, tool.range)
            pull().run {
                move(Offset.Zero, isSure = true)
                end()
            }
            assertFalse(state.canUndo || state.isMoving)
        }

    @Test
    fun `it catches up with a finger that was faster, unless that is gone`() =
        runTest {
            var answer = CompletableDeferred<List<AimedRange>>()
            follow { _, _ -> answer.await() }
            tool.turn(true)
            val stroke = pull()
            stroke.move(at - Offset(0f, 20f), isSure = true)
            assertFalse(state.isMoving)
            answer.complete(sea)
            settle()
            assertEquals(10.0, saturation(ColourRange.AQUA), 0.0)
            stroke.end()

            answer = CompletableDeferred()
            val late = pull()
            late.move(at - Offset(0f, 40f), isSure = true)
            late.end()
            answer.complete(sea)
            settle()
            assertEquals(10.0, saturation(ColourRange.AQUA), 0.0)
            assertFalse(state.isMoving || tool.isPulling)
        }

    @Test
    fun `a second finger takes back what the first one began`() =
        runTest {
            follow { _, _ -> sea }
            tool.turn(true)
            val stroke = pull()
            stroke.move(at - Offset(0f, 40f), isSure = false)
            assertTrue("it could still be none", ticks.isEmpty())
            stroke.cancel()
            assertFalse(state.isChanged || state.canUndo || tool.isPulling)
        }

    @Test
    fun `beside the photo there is nothing to change`() {
        tool.turn(true)
        state.change(state.draft.turned(1))
        assertNull(tool.strokeAt(Offset(10f, 150f), map, reach))
        assertTrue("nor does it turn another dial", tool.takesAll)
    }
}
