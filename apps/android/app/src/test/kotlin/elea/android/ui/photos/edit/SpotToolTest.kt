package elea.android.ui.photos.edit

import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import elea.core.Area
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Place
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import elea.engine.Finder
import elea.engine.NEW_SPOT_SIZE
import elea.engine.PhotoDraft
import elea.engine.stroke
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val WIDTH = 400
private const val HEIGHT = 200

/** Of a spot that covers a speck of dust. */
private const val DUST = 75.0

@OptIn(ExperimentalCoroutinesApi::class)
class SpotToolTest {
    private val state =
        EditorState(Step(PhotoDraft(PhotoSize(WIDTH, HEIGHT)))).also {
            it.stage = Rect(0f, 0f, WIDTH.toFloat(), HEIGHT.toFloat())
        }
    private val work = StandardTestDispatcher()
    private val tool = SpotTool(state, SpotTool.View(size = DUST), work)
    private val reach = MaskReach(handle = 14f, line = 10f, gap = 16f)
    private val map get() = StageMap(state.draft, state.placement)

    /** A wall that is a little uneven, with dust on it, a pixel of which is one of the screen. */
    private fun wall(): Finder {
        val dust = listOf(100 to 60, 300 to 100)
        val pixels =
            ByteArray(WIDTH * HEIGHT * 4) {
                val (x, y) = it / 4 % WIDTH to it / 4 / WIDTH
                when {
                    it % 4 == 3 -> -1
                    dust.any { (across, down) -> x - across in -3..3 && y - down in -3..3 } -> 10
                    else -> (100 + (x * 7 + y * 13) % 5).toByte()
                }
            }
        return Finder(pixels, WIDTH, HEIGHT, WIDTH, HEIGHT)
    }

    private fun onWall(test: suspend TestScope.() -> Unit) =
        runTest(work) {
            backgroundScope.launch { tool.search(::wall) }
            settle()
            test()
        }

    /** Lets all that is being looked for be found. */
    private fun TestScope.settle() {
        do {
            Snapshot.sendApplyNotifications()
            runCurrent()
        } while (Snapshot.current.hasPendingChanges())
        Snapshot.sendApplyNotifications()
        runCurrent()
    }

    private fun tap(
        x: Float,
        y: Float,
    ) = tool.tap(Offset(x, y), map, reach)

    private fun TestScope.set(
        x: Float,
        y: Float,
    ) {
        tap(x, y)
        settle()
    }

    private fun begin(points: List<Offset>): Stroke {
        val stroke = checkNotNull(tool.strokeAt(points.first(), map, reach))
        stroke.begin(points.first())
        points.forEach { stroke.move(it, isSure = true) }
        return stroke
    }

    private fun source() = map.pointOf(checkNotNull(tool.sourceMark).source)

    private val steps get() = state.trail.steps.size - 1

    private fun assertNear(
        expected: Offset,
        actual: Offset,
    ) = assertTrue("$actual", (expected - actual).getDistance() < 1f)

    @Test
    fun `a tap sets a spot once something for it is found`() =
        onWall {
            assertTrue(tap(100f, 60f))
            assertTrue(tool.isSearching)
            assertEquals(1 to 0, tool.awaited.size to state.spots.size)
            settle()
            assertFalse(tool.isSearching)
            assertEquals(1 to 1, state.spots.size to steps)
            assertEquals(0 to null, tool.index to tool.notice)
            assertEquals(DUST, tool.size, 1e-6)
            assertNotNull("what it shows can be moved", tool.sourceMark)
        }

    @Test
    fun `a spot that is left stays as it is, whatever the next one is to do`() =
        onWall {
            set(100f, 60f)
            tool.leave()
            assertEquals(SpotTool.NOBODY, tool.index)
            tool.copy(true)
            assertEquals(listOf(false), state.spots.map { it.copies })
        }

    @Test
    fun `a stroke is one spot, chosen as the last one set`() =
        onWall {
            set(300f, 100f)
            begin(listOf(Offset(60f, 150f), Offset(120f, 150f), Offset(200f, 150f))).end()
            assertEquals("the next is already being drawn", emptyList<Place>(), tool.drawn)
            settle()
            assertEquals(2 to 1, state.spots.size to tool.index)
            assertTrue(
                state.spots
                    .last()
                    .stroke.size > 1,
            )
            assertEquals(2, steps)
        }

    @Test
    fun `a double tap sets one spot`() =
        onWall {
            tap(100f, 60f)
            tap(102f, 60f)
            settle()
            assertEquals(1, state.spots.size)
        }

    @Test
    fun `several wait for each other, and undo takes back the last`() =
        onWall {
            tap(100f, 60f)
            tap(300f, 100f)
            tap(200f, 150f)
            assertTrue(tool.dropLast())
            settle()
            assertEquals(2, state.spots.size)
            assertFalse("the rest are steps", tool.dropLast())
            state.undo()
            assertEquals(1, state.spots.size)
        }

    @Test
    fun `one chosen by hand stays chosen when another is found`() =
        onWall {
            set(100f, 60f)
            tap(300f, 100f)
            tool.choose(0)
            settle()
            assertEquals(2 to 0, state.spots.size to tool.index)
        }

    @Test
    fun `a mark is chosen by a tap and gives the next its size`() =
        onWall {
            set(100f, 60f)
            tool.resize(90.0)
            tool.settleSize()
            settle()
            set(300f, 100f)
            tool.resize(60.0)
            tool.settleSize()
            settle()
            tap(100f, 60f)
            assertEquals(0, tool.index)
            assertEquals(90.0, tool.size, 1e-6)
            assertEquals(2, state.spots.size)
            assertEquals("choosing is no step", 4, steps)
        }

    @Test
    fun `dragging what a spot shows is one step and leaves it where it is`() =
        onWall {
            set(100f, 60f)
            val (before, from) = state.spots.single() to source()
            val stroke = begin(listOf(from, from + Offset(10f, 0f), from + Offset(20f, 5f)))
            assertEquals(from + Offset(20f, 5f), tool.finger)
            assertTrue(state.isMoving)
            stroke.end()
            settle()
            assertNull(tool.finger)
            assertEquals(2, steps)
            assertNear(from + Offset(20f, 5f), source())
            assertEquals(before.stroke, state.spots.single().stroke)
        }

    @Test
    fun `a second finger leaves the source where it was`() =
        onWall {
            set(100f, 60f)
            val before = state.spots.single()
            begin(listOf(source(), source() + Offset(20f, 0f))).cancel()
            settle()
            assertEquals(before to 1, state.spots.single() to steps)
            assertFalse(state.isMoving)
        }

    @Test
    fun `a source on something else is said to fit badly, until the next action`() =
        onWall {
            set(100f, 60f)
            tool.showMarks(false)
            tool.showMarks(true)
            begin(listOf(source(), Offset(300f, 100f))).end()
            settle()
            assertEquals(SpotNotice.POOR, tool.notice)
            tool.resize(80.0)
            assertNull(tool.notice)
        }

    @Test
    fun `what is said about a spot goes with an undo of it, also when it was yet to be looked at`() =
        onWall {
            set(100f, 60f)
            begin(listOf(source(), Offset(300f, 100f))).end()
            settle()
            assertEquals(SpotNotice.POOR, tool.notice)
            state.undo()
            assertNull(tool.notice)
            begin(listOf(source(), Offset(300f, 100f))).end()
            state.undo()
            settle()
            assertNull(tool.notice)
        }

    @Test
    fun `a spot is dragged as a whole and shows something else there`() =
        onWall {
            begin(listOf(Offset(60f, 150f), Offset(160f, 150f))).end()
            settle()
            val before = state.spots.single()
            val stroke = begin(listOf(Offset(100f, 150f), Offset(100f, 130f)))
            assertTrue(tool.isChanging)
            assertNull("it will be another", tool.sourceMark)
            assertEquals("it is laid down first", before, state.spots.single())
            stroke.end()
            settle()
            val after = state.spots.single()
            val (first, second) = before.stroke.first() to after.stroke.first()
            assertEquals(first.y - 20.0 / WIDTH, second.y, 1e-3)
            assertEquals(2 to 0, steps to tool.index)
        }

    @Test
    fun `what is found while a source is dragged waits for the finger`() =
        onWall {
            set(100f, 60f)
            tap(300f, 100f)
            tool.choose(0)
            val from = source()
            val stroke = begin(listOf(from, from + Offset(15f, 0f)))
            settle()
            assertTrue(state.isMoving && tool.isSearching)
            assertEquals(1, state.spots.size)
            stroke.end()
            settle()
            assertEquals(2 to 0, state.spots.size to tool.index)
            assertNear(from + Offset(15f, 0f), source())
        }

    @Test
    fun `a new size keeps what a spot shows if it still can`() =
        onWall {
            set(100f, 60f)
            val before = state.spots.single()
            tool.resize(70.0)
            assertTrue(tool.isSizing)
            assertEquals("only once it is let go", before, state.spots.single())
            tool.settleSize()
            settle()
            val after = state.spots.single()
            assertTrue(after.radius < before.radius)
            assertEquals(before.pieces, after.pieces)
            tool.resize(70.0)
            tool.settleSize()
            assertFalse("it has that size", tool.isSearching)
        }

    @Test
    fun `heal and copy are for the chosen spot and the next`() =
        onWall {
            tool.copy(true)
            set(100f, 60f)
            assertTrue(state.spots.single().copies)
            tool.copy(true)
            assertEquals("nothing changed", 1, steps)
            tool.copy(false)
            assertEquals(false to 2, state.spots.single().copies to steps)
            set(300f, 100f)
            assertFalse(state.spots.last().copies)
        }

    @Test
    fun `a deleted spot takes along what it was to become`() =
        onWall {
            set(100f, 60f)
            tool.resize(90.0)
            tool.settleSize()
            tool.delete()
            assertFalse(tool.isSearching)
            settle()
            assertEquals(0 to -1, state.spots.size to tool.index)
            state.undo()
            assertEquals(1, state.spots.size)
        }

    @Test
    fun `an undone spot is not found again`() =
        onWall {
            set(100f, 60f)
            tool.resize(90.0)
            tool.settleSize()
            state.undo()
            settle()
            assertEquals(emptyList<RetouchSpot>(), state.spots)
            assertFalse(tool.isSearching)
        }

    @Test
    fun `where nothing fits nothing is set, and that is said`() =
        onWall {
            tool.resize(100.0)
            tool.settleSize()
            // There is no room beside a stroke that covers nearly all.
            val rows = (0..8).flatMap { row -> listOf(5f, 395f).map { Offset(it, 5f + row * 23) } }
            begin(rows).end()
            settle()
            assertEquals(SpotNotice.NONE, tool.notice)
            assertEquals(0 to 0, state.spots.size to steps)
            assertFalse(tool.isSearching)
        }

    @Test
    fun `a photo takes no more than a hundred`() =
        onWall {
            val spots =
                List(100) {
                    val place = Place(0.02 + it % 10 * 0.02, 0.02 + it / 10 * 0.02)
                    RetouchSpot(0.002, pieces = listOf(RetouchPiece(listOf(place), Place(0.01, 0.0))))
                }
            state.retouch(spots)
            tap(300f, 100f)
            assertEquals(SpotNotice.FULL to false, tool.notice to tool.isSearching)
        }

    @Test
    fun `without marks nothing is taken hold of, but spots are set`() =
        onWall {
            set(100f, 60f)
            tool.showMarks(false)
            tap(100f, 60f)
            assertTrue(tool.isSearching)
            settle()
            tool.showMarks(true)
            tool.isFull = true
            assertFalse(tool.hasMarks)
        }

    @Test
    fun `of two that are close a finger takes the closer one`() =
        onWall {
            val spot = { x: Double ->
                RetouchSpot(0.01, pieces = listOf(RetouchPiece(listOf(Place(x, 0.2)), Place(0.0, 0.1))))
            }
            state.retouch(listOf(spot(0.5), spot(0.53)))
            tool.choose(0)
            tap(207f, 80f)
            assertEquals(1, tool.index)
        }

    @Test
    fun `what the crop leaves out is no place for a spot`() =
        onWall {
            set(100f, 60f)
            state.change(PhotoDraft.of(PhotoEdit(crop = Area(0.5, 0.0, 0.5, 1.0)), state.draft.size))
            assertEquals(listOf(null), tool.marks)
            val outside = map.pointOf(Place(0.25, 0.2))
            assertFalse(tool.tap(outside, map, reach))
            assertNull(tool.strokeAt(outside, map, reach))
        }

    @Test
    fun `a screen reader moves a source as seen, a step each`() =
        onWall {
            state.change(state.draft.turned(1))
            val at = map.pointOf(Place(0.25, 0.15))
            set(at.x, at.y)
            val from = source()
            tool.nudge(Offset(0f, 1f))
            settle()
            val way = source() - from
            assertTrue("$way", way.y > 0 && way.x in -0.5f..0.5f)
            assertEquals(3, steps)
        }

    @Test
    fun `what is chosen and waits comes back with the editor`() =
        onWall {
            set(100f, 60f)
            tool.showMarks(false)
            tap(300f, 100f)
            val saver = SpotTool.saver(state)
            val back = checkNotNull(saver.restore(checkNotNull(with(saver) { SaverScope { true }.save(tool) })))
            assertEquals(listOf(true, false), listOf(back.isSearching, back.showsMarks))
            assertEquals(tool.size to tool.index, back.size to back.index)
            assertNotEquals(NEW_SPOT_SIZE, back.size)
        }

    @Test
    fun `what another version of the app kept is left`() {
        assertNull(SpotTool.saver(state).restore("""{"chosen":3}"""))
    }

    @Test
    fun `a loupe marks only the brush while a finger draws`() =
        onWall {
            assertEquals(emptyList<List<Place>>(), tool.aims)
            set(100f, 60f)
            tap(300f, 100f)
            tool.choose(0)
            val stroke = begin(listOf(Offset(60f, 150f), Offset(120f, 150f), Offset(200f, 150f)))
            assertTrue("a spot is chosen and another looked for", tool.sourceMark != null && tool.isSearching)
            assertNear(Offset(200f, 150f), map.pointOf(tool.aims.single().single()))
            stroke.end()
            assertEquals(emptyList<List<Place>>(), tool.aims)
        }

    @Test
    fun `a loupe marks only the source while that is dragged, where it is and not where the finger is`() =
        onWall {
            set(100f, 60f)
            tap(300f, 100f)
            tool.choose(0)
            val (from, aside) = source() to Offset(4f, 0f)
            val stroke = begin(listOf(from + aside, from + aside + Offset(20f, 5f)))
            assertNear(from + Offset(20f, 5f), map.pointOf(tool.aims.single().single()))
            stroke.cancel()
            assertEquals(emptyList<List<Place>>(), tool.aims)
        }

    @Test
    fun `a loupe marks only the spot while that is dragged, unless it was undone meanwhile`() =
        onWall {
            set(300f, 100f)
            begin(listOf(Offset(60f, 150f), Offset(160f, 150f))).end()
            settle()
            val stroke = begin(listOf(Offset(100f, 150f), Offset(100f, 130f)))
            assertEquals(listOf(tool.outline?.points), tool.aims)
            assertNear(Offset(60f, 130f), map.pointOf(tool.aims.single().first()))
            state.undo()
            tool.choose(0)
            stroke.move(Offset(100f, 120f), isSure = true)
            assertEquals(emptyList<List<Place>>(), tool.aims)
        }

    @Test
    fun `a loupe stays off the finger and on the stage`() {
        val stage = Size(400f, 600f)
        assertEquals(Offset(200f, 204f), loupeAt(Offset(200f, 300f), stage, 52f, 96f))
        assertEquals(Offset(52f, 204f), loupeAt(Offset(10f, 300f), stage, 52f, 96f))
        assertEquals("at the top to the left", Offset(204f, 60f), loupeAt(Offset(300f, 60f), stage, 52f, 96f))
        assertEquals("or to the right", Offset(146f, 52f), loupeAt(Offset(50f, 20f), stage, 52f, 96f))
    }
}
