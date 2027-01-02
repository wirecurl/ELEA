package elea.android.ui.photos.edit

import elea.core.Perspective
import elea.core.PhotoSize
import elea.engine.Level
import elea.engine.PhotoDraft
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LevellingTest {
    private val start = PhotoDraft(PhotoSize(4000, 3000))
    private val state = EditorState(Step(start))
    private val found = Level(-2.5, Perspective(vertical = 30.0, horizontal = 4.0))

    @Test
    fun `a photo is levelled in one step, and only once`() =
        runTest {
            assertEquals(Levelling.CHANGED, state.level(tilts = true) { found })
            assertEquals(found, Level(state.draft.straighten, state.draft.tilt))
            assertEquals(Levelling.LEVEL, state.level(tilts = true) { found })
            state.undo()
            assertEquals(start, state.draft)
            assertFalse(state.canUndo)
        }

    @Test
    fun `where the server draws no perspective, that stays as it is`() =
        runTest {
            assertEquals(Levelling.CHANGED, state.level(tilts = false) { found })
            assertEquals(start.straightenedTo(-2.5), state.draft)
        }

    @Test
    fun `a photo that tells nothing or is too small stays as it is`() =
        runTest {
            state.change(start.straightenedTo(5.0))
            assertEquals(Levelling.UNCLEAR, state.level(tilts = true) { null })
            assertEquals(5.0, state.draft.straighten, 0.0)
            val tiny = EditorState(Step(PhotoDraft(PhotoSize(80, 65))))
            assertEquals(Levelling.UNCLEAR, tiny.level(tilts = true) { found })
            assertTrue(tiny.isOriginal)
        }

    @Test
    fun `turned while its lines are looked for, it is looked at again`() =
        runTest {
            val asked = mutableListOf<Int>()
            state.level(tilts = true) {
                asked += it.quarterTurns
                if (asked.size == 1) state.change(state.draft.turned(1))
                found
            }
            assertEquals(listOf(0, 1), asked)
            assertEquals(found.tilt, state.draft.tilt)
        }
}
