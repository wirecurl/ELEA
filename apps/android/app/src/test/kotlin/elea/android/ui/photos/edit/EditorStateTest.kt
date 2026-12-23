package elea.android.ui.photos.edit

import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import elea.core.Area
import elea.core.CropBox
import elea.core.CropGrip
import elea.core.CropRatio
import elea.core.PhotoDraft
import elea.core.PhotoEdit
import elea.core.PhotoSize
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class EditorStateTest {
    private val start = PhotoDraft(PhotoSize(4000, 3000))
    private val state = EditorState(start)

    @Test
    fun `steps are undone and redone in order, until something else is done`() {
        val turned = start.turned(1)
        val level = turned.straightenedTo(3.0)
        state.change(turned)
        state.change(level)
        assertTrue(state.canUndo)
        assertFalse(state.canRedo)

        state.undo()
        assertEquals(turned, state.draft)
        state.undo()
        assertEquals(start, state.draft)
        assertFalse(state.canUndo)
        state.undo()
        assertEquals("nothing left", start, state.draft)

        state.redo()
        state.redo()
        assertEquals(level, state.draft)
        assertFalse(state.canRedo)

        state.undo()
        state.change(turned.flipped())
        assertFalse("it would lead to what is no longer there", state.canRedo)
    }

    @Test
    fun `a gesture is one step, and none when it changed nothing`() {
        state.begin()
        (1..20).forEach { state.show(start.straightenedTo(it / 2.0)) }
        state.end()
        state.undo()
        assertEquals(start, state.draft)
        assertFalse(state.canUndo)

        state.begin()
        state.show(start.straightenedTo(1.0))
        state.show(start)
        state.end()
        assertFalse(state.canUndo)
        assertTrue("and what was undone can still be redone", state.canRedo)
    }

    @Test
    fun `a step in the middle of a gesture ends that first`() {
        val level = start.straightenedTo(5.0)
        state.begin()
        state.show(level)
        state.change(level.turned(1))
        state.undo()
        assertEquals(level, state.draft)
        state.undo()
        assertEquals(start, state.draft)
    }

    @Test
    fun `only so many steps are kept`() {
        repeat(60) { state.change(state.draft.turned(1)) }
        var undone = 0
        while (state.canUndo) {
            state.undo()
            undone += 1
        }
        assertEquals(50, undone)
    }

    @Test
    fun `turning all the way round and choosing a ratio the photo has change nothing`() {
        repeat(4) { state.change(state.draft.turned(1)) }
        assertFalse(state.isChanged)
        state.change(checkNotNull(start.with(CropRatio.ORIGINAL)))
        assertFalse(state.isChanged)
        assertTrue(state.isOriginal)
        state.change(checkNotNull(start.with(CropRatio.SQUARE)))
        assertTrue(state.isChanged)
    }

    @Test
    fun `an edit can be taken back to the original, which is a change of its own`() {
        val edited = EditorState(PhotoDraft.of(PhotoEdit(quarterTurns = 1), PhotoSize(4000, 3000)))
        assertFalse(edited.isChanged)
        assertFalse(edited.isOriginal)
        edited.reset()
        assertTrue(edited.isChanged)
        assertTrue(edited.isOriginal)
        edited.undo()
        assertFalse(edited.isChanged)
    }

    @Test
    fun `all of it outlasts the end of the process`() {
        val drafts =
            listOf(
                PhotoDraft(PhotoSize(4000, 3000), area = Area(0.1, 0.2, 0.3, 0.4)),
                PhotoDraft(PhotoSize(4000, 3000), mirrored = true, straighten = -7.5, ratio = CropRatio.THREE_TO_TWO),
                PhotoDraft(PhotoSize(4000, 3000), quarterTurns = 3, ratio = CropRatio.SQUARE, upright = true),
            )
        drafts.forEach(state::change)
        state.undo()
        val saved = with(EditorState.Saver) { SaverScope { true }.save(state) }
        val back = checkNotNull(EditorState.Saver.restore(checkNotNull(saved)))
        assertEquals(start, back.start)
        assertEquals(drafts[1], back.draft)
        assertTrue(back.canRedo)
        back.redo()
        assertEquals(drafts[2], back.draft)
        repeat(3) { back.undo() }
        assertEquals(start, back.draft)
        assertFalse(back.canUndo)
    }

    @Test
    fun `the crop fills the room as far as its shape allows`() {
        val room = Rect(100f, 100f, 500f, 900f)
        val placement = Placement.of(CropBox(1000.0, 0.0, 2000.0, 1000.0), room)
        assertEquals(0.2f, placement.scale)
        assertEquals(Rect(100f, 400f, 500f, 600f), placement.rectOf(CropBox(1000.0, 0.0, 2000.0, 1000.0)))
    }

    @Test
    fun `the photo stays where it is while a side is dragged over it`() {
        state.room = Rect(0f, 0f, 400f, 300f)
        val before = state.placement
        state.hold()
        state.show(start.dragged(CropGrip(1, 0), -2000.0, 0.0))
        assertEquals(before, state.placement)
        assertEquals(Rect(0f, 0f, 200f, 300f), state.placement.rectOf(state.draft.crop))
    }

    @Test
    fun `a finger takes hold of corners and sides, and leaves the middle of a narrow crop for moving it`() {
        val box = Rect(100f, 100f, 500f, 400f)

        fun grip(
            x: Float,
            y: Float,
        ) = gripAt(Offset(x, y), box, reach = 50f)
        assertEquals(CropGrip(-1, -1), grip(80f, 120f))
        assertEquals(CropGrip(1, 1), grip(520f, 440f))
        assertEquals(CropGrip(0, -1), grip(300f, 60f))
        assertEquals(CropGrip(1, 0), grip(460f, 250f))
        assertNull(grip(300f, 250f))
        assertNull("too far out", grip(300f, 40f))

        val narrow = Rect(100f, 100f, 130f, 900f)
        assertNull(gripAt(Offset(115f, 500f), narrow, reach = 50f))
        assertEquals(CropGrip(-1, 0), gripAt(Offset(102f, 500f), narrow, reach = 50f))
    }

    @Test
    fun `a finger feels each degree, and more so when it is level`() {
        assertNull(tick(1.2, 1.2))
        assertNull(tick(1.2, 1.8))
        assertEquals(HapticFeedbackType.SegmentFrequentTick, tick(1.8, 2.1))
        assertEquals(HapticFeedbackType.SegmentFrequentTick, tick(-1.8, -2.1))
        assertEquals(HapticFeedbackType.SegmentTick, tick(0.5, 0.0))
        assertEquals("past it in one go", HapticFeedbackType.SegmentTick, tick(-0.5, 0.6))
        assertNull("off again", tick(0.0, 0.5))
    }

    @Test
    fun `almost level is level, and there is an end`() {
        assertEquals(0.0, levelled(0.3), 0.0)
        assertEquals(0.0, levelled(-0.39), 0.0)
        assertEquals(-0.5, levelled(-0.46), 0.0)
        assertEquals(12.3, levelled(12.34), 0.0)
        assertEquals(45.0, levelled(80.0), 0.0)
    }
}
