package elea.android.ui.photos.edit

import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import elea.core.Area
import elea.core.MOST_EYES
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Place
import elea.core.RedEye
import elea.engine.EyeFound
import elea.engine.EyeSearch
import elea.engine.PhotoDraft
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.hypot

private const val WIDTH = 400
private const val HEIGHT = 200

/** The file has as many more pixels along each side as the preview, of which one is one of the screen. */
private const val MORE = 5

/** Of looking something up, two for each eye: enough for all that a test waits for. */
private const val ROUNDS = 8

@OptIn(ExperimentalCoroutinesApi::class)
class EyeToolTest {
    private val state =
        EditorState(Step(PhotoDraft(PhotoSize(WIDTH * MORE, HEIGHT * MORE)))).also {
            it.stage = Rect(0f, 0f, WIDTH.toFloat(), HEIGHT.toFloat())
        }
    private val tool = EyeTool(state)
    private val reach = MaskReach(handle = 14f, line = 10f, gap = 16f)
    private val map get() = StageMap(state.draft, state.placement)

    /** Where pupils are on the screen, and how large: the last one is too small for the preview. */
    private val large = Offset(100f, 60f) to 9.0
    private val other = Offset(150f, 60f) to 8.0
    private val small = Offset(300f, 100f) to 2.0

    /** Skin with those eyes. */
    private inner class Faces : EyePictures {
        override val side = WIDTH
        var hasFile = true
        var filesRead = 0

        private fun look(
            search: EyeSearch,
            more: Int,
        ): EyeFound {
            val (wide, high) = WIDTH * more to HEIGHT * more
            val part = search.area(wide, high)
            val pixels =
                ByteArray(part.width * part.height * 4) {
                    val x = (it / 4 % part.width + part.left + 0.5) / more
                    val y = (it / 4 / part.width + part.top + 0.5) / more
                    val off = listOf(large, other, small).minOf { (at, radius) -> hypot(x - at.x, y - at.y) / radius }
                    val colour =
                        when {
                            off < 1 -> listOf(190, 40, 45, 255)
                            off < 2 -> listOf(70, 105, 135, 255)
                            else -> listOf(205, 155, 130, 255)
                        }
                    colour[it % 4].toByte()
                }
            return search.run(pixels, part, wide, high)
        }

        override suspend fun inPreview(search: EyeSearch): EyeFound {
            delay(1)
            return look(search, more = 1)
        }

        override suspend fun inFile(search: EyeSearch): EyeFound? {
            delay(1)
            filesRead += 1
            return if (hasFile) look(search, MORE) else null
        }
    }

    private val faces = Faces()

    private fun onFaces(test: suspend TestScope.() -> Unit) =
        runTest {
            backgroundScope.launch { tool.search(faces) }
            settle()
            test()
        }

    /** Lets all that is being looked for be found. */
    private fun TestScope.settle() =
        repeat(ROUNDS) {
            Snapshot.sendApplyNotifications()
            advanceTimeBy(2)
        }

    private fun tap(at: Offset) = tool.tap(at, map, reach)

    private fun TestScope.correct(at: Offset) {
        tap(at)
        settle()
    }

    private fun drag(
        from: Offset,
        to: Offset,
    ): Stroke {
        val stroke = checkNotNull(tool.strokeAt(from, map, reach))
        stroke.begin(from)
        stroke.move(to, isSure = true)
        return stroke
    }

    private fun assertOn(
        expected: Pair<Offset, Double>,
        eye: RedEye,
    ) {
        val (at, radius) = expected
        assertTrue("$eye", (map.pointOf(eye.at) - at).getDistance() < 1f)
        assertTrue("$eye", eye.radius * WIDTH in radius * 0.8..radius * 1.6)
    }

    private val steps get() = state.trail.steps.size - 1

    @Test
    fun `a tap beside a large pupil corrects it without the file`() =
        onFaces {
            assertTrue(tap(large.first + Offset(6f, 4f)))
            assertTrue(tool.isSearching)
            settle()
            assertOn(large, state.eyes.single())
            assertEquals(Triple(0, 1, 0), Triple(tool.index, steps, faces.filesRead))
            assertNull(tool.notice)
        }

    @Test
    fun `a small pupil is looked for in the file`() =
        onFaces {
            tap(small.first)
            Snapshot.sendApplyNotifications()
            advanceTimeBy(2)
            assertTrue("it says so", tool.needsFile)
            settle()
            assertFalse(tool.needsFile)
            assertOn(small, state.eyes.single())
            assertEquals(1, faces.filesRead)
        }

    @Test
    fun `without the file, what the preview has will do`() =
        onFaces {
            faces.hasFile = false
            correct(small.first)
            assertEquals(1 to 1, faces.filesRead to state.eyes.size)
            correct(Offset(200f, 150f))
            assertEquals(EyeNotice.NONE to 1, tool.notice to state.eyes.size)
        }

    @Test
    fun `where no pupil is, nothing changes and it says so until something is done`() =
        onFaces {
            correct(Offset(200f, 150f))
            assertEquals(EyeNotice.NONE, tool.notice)
            assertEquals(0 to 0, state.eyes.size to steps)
            correct(large.first)
            assertNull(tool.notice)
            correct(Offset(200f, 150f))
            state.undo()
            assertNull("it was about something else", tool.notice)
        }

    @Test
    fun `a pupil is never corrected twice, neither by a double tap nor by one beside its ring`() =
        onFaces {
            tap(large.first)
            tap(large.first + Offset(2f, 0f))
            settle()
            assertEquals(1, state.eyes.size)
            correct(other.first)
            tool.showMarks(false)
            correct(large.first)
            assertEquals("it is chosen", 2 to 0, state.eyes.size to tool.index)
        }

    @Test
    fun `a ring is chosen by a tap, deleted and brought back`() =
        onFaces {
            correct(large.first)
            correct(other.first)
            tap(large.first)
            assertEquals(0 to false, tool.index to tool.isSearching)
            tool.delete()
            assertOn(other, state.eyes.single())
            assertEquals(EyeTool.NOBODY, tool.index)
            state.undo()
            assertEquals(2, state.eyes.size)
            tool.delete(7)
            assertEquals(2, state.eyes.size)
        }

    @Test
    fun `a ring is dragged to another pupil in one step, and stays where there is none`() =
        onFaces {
            correct(large.first)
            val first = state.eyes.single()
            val stroke = drag(large.first, Offset(200f, 150f))
            assertNotNull("a loupe shows what is under the finger", tool.finger)
            assertEquals(first, tool.moved?.first)
            stroke.end()
            assertTrue(tool.isLeaving(first))
            settle()
            assertEquals(EyeNotice.NONE to listOf(first), tool.notice to state.eyes)
            drag(large.first + Offset(3f, 0f), other.first).end()
            settle()
            assertOn(other, state.eyes.single())
            assertEquals(2, steps)
            assertNull(tool.moved)
            drag(other.first, large.first).cancel()
            settle()
            assertOn(other, state.eyes.single())
        }

    @Test
    fun `a ring dragged onto another one leaves both`() =
        onFaces {
            correct(large.first)
            correct(other.first)
            drag(large.first, other.first).end()
            settle()
            assertEquals(2 to 1, state.eyes.size to tool.index)
        }

    @Test
    fun `an eye that is gone when another pupil is found stays gone`() =
        onFaces {
            correct(large.first)
            drag(large.first, other.first).end()
            state.undo()
            settle()
            assertEquals(0, state.eyes.size)
            state.redo()
            drag(large.first, other.first).end()
            tool.delete(0)
            assertFalse("nobody waits for it", tool.isSearching)
        }

    @Test
    fun `an undo takes back what is being looked for first`() =
        onFaces {
            assertFalse(tool.dropLast())
            correct(large.first)
            tap(other.first)
            assertTrue(tool.dropLast())
            settle()
            assertEquals(1, state.eyes.size)
        }

    @Test
    fun `fingers do nothing beside the photo, and take no ring that is not to be seen`() =
        onFaces {
            correct(large.first)
            state.stage = Rect(0f, 0f, WIDTH.toFloat(), HEIGHT * 2f)
            assertFalse(tap(Offset(100f, 10f)))
            state.stage = Rect(0f, 0f, WIDTH.toFloat(), HEIGHT.toFloat())
            assertNull("on the photo there is nothing to drag", tool.strokeAt(Offset(200f, 150f), map, reach))
            assertNotNull(tool.strokeAt(large.first, map, reach))
            tool.isFull = true
            assertNull(tool.strokeAt(large.first, map, reach))
            tool.isFull = false
            tool.showMarks(false)
            assertNull(tool.strokeAt(large.first, map, reach))
            tool.showMarks(true)
            state.change(PhotoDraft.of(PhotoEdit(crop = Area(0.5, 0.0, 0.5, 1.0)), state.draft.size))
            val outside = map.pointOf(state.eyes.single().at)
            assertNull("the crop leaves it out", tool.strokeAt(outside, map, reach))
        }

    @Test
    fun `a photo takes no more than it can have`() =
        onFaces {
            val eye = RedEye(Place(0.9, 0.4), radius = 0.001, least = 1.5)
            state.darken(List(MOST_EYES - 1) { eye.copy(at = Place(it / 400.0, 0.45)) })
            tap(large.first)
            tap(other.first)
            assertEquals(EyeNotice.FULL, tool.notice)
            settle()
            assertEquals(MOST_EYES, state.eyes.size)
        }

    @Test
    fun `what was being looked for goes on once Android brings the app back`() =
        runTest {
            tool.turn(true)
            tap(large.first)
            val kept = with(EyeTool.saver(state)) { checkNotNull(SaverScope { true }.save(tool)) }
            val back = checkNotNull(EyeTool.saver(state).restore(kept))
            assertTrue(back.isOn && back.isSearching)
            backgroundScope.launch { back.search(faces) }
            settle()
            assertOn(large, state.eyes.single())
            assertNull("of another version", EyeTool.saver(state).restore("""{"index":"first"}"""))
        }
}
