package elea.android.ui.photos.trim

import androidx.compose.runtime.saveable.SaverScope
import elea.core.VideoTrim
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TrimStateTest {
    private val state = TrimState(10_040, VideoTrim(0, 10_040))

    @Test
    fun `an edge goes in tenths of a second, but to the very end`() {
        state.move(Edge.START, 1_249)
        assertEquals(1_200, state.part.startMs)
        state.move(Edge.END, 8_250)
        assertEquals(8_300, state.part.endMs)
        state.move(Edge.END, 10_000)
        assertEquals("the last step is shorter", 10_040, state.part.endMs)
        state.move(Edge.START, -500)
        assertEquals(0, state.part.startMs)
        state.move(Edge.END, 99_000)
        assertTrue(state.isWhole)
    }

    @Test
    fun `leaves a second, and all of a video that is no longer`() {
        state.move(Edge.START, 9_900)
        assertEquals(VideoTrim(9_040, 10_040), state.part)
        state.move(Edge.END, 0)
        assertEquals(VideoTrim(9_040, 10_040), state.part)

        val short = TrimState(700, VideoTrim(0, 700))
        short.move(Edge.START, 400)
        short.move(Edge.END, 200)
        assertTrue(short.isWhole)
    }

    @Test
    fun `a move is one step to go back to, however far it went`() {
        assertFalse(state.canUndo)
        listOf(1_000L, 2_000, 3_000).forEach { state.move(Edge.START, it) }
        assertTrue(state.isChanged)
        assertFalse("not while the finger is down", state.canUndo)
        state.settle()
        state.settle()
        state.change(VideoTrim(3_000, 5_000))
        state.undo()
        assertEquals(VideoTrim(3_000, 10_040), state.part)
        state.undo()
        assertFalse(state.canUndo)
        assertFalse(state.isChanged)
        state.undo()
        state.redo()
        assertEquals(3_000, state.part.startMs)
        assertTrue(state.canRedo)
        state.change(VideoTrim(4_000, 6_000))
        assertFalse("another way leaves the old one", state.canRedo)
        state.redo()
        assertEquals(VideoTrim(4_000, 6_000), state.part)
    }

    @Test
    fun `undo while a finger moves an edge goes back to before that`() {
        state.move(Edge.START, 2_000)
        state.undo()
        assertEquals(0, state.part.startMs)
        state.redo()
        assertEquals(2_000, state.part.startMs)
    }

    @Test
    fun `outlasts the app being put away`() {
        state.change(VideoTrim(1_000, 5_000))
        state.change(VideoTrim(1_000, 4_000))
        state.undo()
        val saved = with(TrimState.Saver) { checkNotNull(SaverScope { true }.save(state)) }
        val restored = checkNotNull(TrimState.Saver.restore(saved))
        assertEquals(VideoTrim(1_000, 5_000), restored.part)
        assertEquals(10_040, restored.wholeMs)
        restored.redo()
        assertEquals(VideoTrim(1_000, 4_000), restored.part)
        restored.undo()
        restored.undo()
        assertFalse(restored.isChanged)
    }
}
