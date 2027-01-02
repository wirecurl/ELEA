package elea.android.ui.photos.edit

import androidx.compose.runtime.saveable.SaverScope
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import elea.core.Area
import elea.core.BrightnessRange
import elea.core.BrushStroke
import elea.core.Gradient
import elea.core.Mask
import elea.core.Perspective
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Place
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import elea.core.Tilt
import elea.engine.Base
import elea.engine.Colour
import elea.engine.CropBox
import elea.engine.CropGrip
import elea.engine.CropRatio
import elea.engine.PhotoDraft
import elea.engine.Section
import elea.engine.Setting
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.util.zip.DeflaterOutputStream

class EditorStateTest {
    private val start = PhotoDraft(PhotoSize(4000, 3000))
    private val state = EditorState(Step(start))
    private val zoom = StageZoom()
    private val brighter = Colour.PLAIN.with(Setting.EXPOSURE, 1.0)

    @Test
    fun `an edit that is only opened is no change, whatever its angle and its crop`() {
        val square = Area(0.25, 0.25, 0.375, 0.5)
        for (saved in listOf(
            PhotoEdit(straighten = -2.25, crop = square),
            PhotoEdit(straighten = -2.25, crop = square, perspective = Perspective(vertical = -0.5)),
            PhotoEdit(quarterTurns = 1, crop = Area(0.25, 0.25, 0.5, 0.375)),
        )) {
            val opened = EditorState(Step(PhotoDraft.of(saved, start.size)))
            opened.begin()
            opened.end()
            assertFalse("touched, but not changed", opened.isChanged || opened.canUndo)
            val kept = checkNotNull(KeptTrail.restore(KeptTrail.save(opened.trail)))
            assertTrue(
                "$saved",
                kept.shown.draft.edit
                    .isLike(saved),
            )
            assertEquals(saved.straighten, kept.shown.draft.straighten, 0.0)
        }
    }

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
        repeat(500) { state.change(state.draft.turned(1)) }
        assertEquals(200, state.trail.steps.size)
        var undone = 0
        while (state.canUndo) {
            state.undo()
            undone += 1
        }
        assertEquals(199, undone)
        assertEquals("the photo as it was opened stays", start, state.draft)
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
        val edited = EditorState(Step(PhotoDraft.of(PhotoEdit(quarterTurns = 1), PhotoSize(4000, 3000)), brighter))
        assertFalse(edited.isChanged)
        assertFalse(edited.isOriginal)
        edited.reset()
        assertTrue(edited.isChanged)
        assertTrue(edited.isOriginal)
        assertEquals("light and colour go too", Colour.PLAIN, edited.colour)
        edited.undo()
        assertFalse("and come back in the same step", edited.isChanged)
        assertEquals(brighter, edited.colour)
    }

    @Test
    fun `all of it outlasts the end of the process`() {
        val drafts =
            listOf(
                PhotoDraft(PhotoSize(4000, 3000), area = Area(0.1, 0.2, 0.3, 0.4)),
                PhotoDraft(PhotoSize(4000, 3000), mirrored = true, straighten = -7.5, ratio = CropRatio.THREE_TO_TWO),
                PhotoDraft(PhotoSize(4000, 3000), quarterTurns = 3, ratio = CropRatio.SQUARE, upright = true)
                    .tiltedTo(Tilt.VERTICAL, 30.0)
                    .tiltedTo(Tilt.HORIZONTAL, -7.0),
            )
        drafts.forEach(state::change)
        state.change(brighter)
        repeat(2) { state.undo() }
        val saved = with(EditorState.Saver) { SaverScope { true }.save(state) }
        val back = checkNotNull(EditorState.Saver.restore(checkNotNull(saved)))
        assertEquals(state.trail, back.trail)
        assertEquals(drafts[1], back.draft)
        assertTrue(back.canRedo)
        back.redo()
        assertEquals(drafts[2] to Colour.PLAIN, back.draft to back.colour)
        back.redo()
        assertEquals(drafts[2] to brighter, back.draft to back.colour)
        assertFalse(back.canRedo)
        repeat(4) { back.undo() }
        assertEquals(start, back.draft)
        assertFalse(back.canUndo)
    }

    /** A mask of so many strokes with a hundred points each, no two of them alike. */
    private fun painted(strokes: IntRange) =
        Mask(
            strokes =
                strokes.map { stroke ->
                    BrushStroke(0.1, 50.0, points = List(100) { Place(stroke.toDouble(), it / 97.0) })
                },
        )

    private fun kept(state: EditorState): EditorState {
        val saved = with(EditorState.Saver) { SaverScope { true }.save(state) }
        return checkNotNull(EditorState.Saver.restore(checkNotNull(saved)))
    }

    @Test
    fun `masks come back with the steps that made them`() {
        val sky =
            Mask(Gradient(Place(0.5, 0.1), Place(0.5, 0.4)), inverted = true, brightness = BrightnessRange(20.0, 90.0))
        state.change(listOf(sky))
        (1..30).forEach { state.change(listOf(sky.copy(adjustments = mapOf("tint" to 5.0)), painted(1..it))) }
        state.undo()
        assertEquals(state.trail, kept(state).trail)
        assertEquals(29, kept(state).masks[1].strokes.size)
    }

    @Test
    fun `spots come back with the steps that made them`() {
        val spots =
            List(3) { RetouchSpot(0.01, pieces = listOf(RetouchPiece(listOf(Place(it / 9.0, 0.3)), Place(0.05, 0.0)))) }
        (1..3).forEach { state.change(state.now.with(spots.take(it))) }
        state.change(state.now.with(spots.drop(1)))
        state.undo()
        assertEquals(state.trail, kept(state).trail)
        assertEquals(spots, kept(state).now.retouch.spots)
        assertTrue("they are no light", state.isPlain && !state.isOriginal)
        state.reset()
        assertTrue(state.isOriginal)
    }

    @Test
    fun `what another version of the app kept is left alone`() {
        state.change(brighter)
        val saved = with(EditorState.Saver) { SaverScope { true }.save(state) } as List<*>
        val before = """{"colours":["{}","{}"],"strokes":[],"masks":[[],[]]}"""
        val bytes = ByteArrayOutputStream()
        DeflaterOutputStream(bytes).use { it.write(before.toByteArray()) }
        assertNull(EditorState.Saver.restore(saved.dropLast(1) + bytes.toByteArray()))
    }

    @Test
    fun `when the steps are more than Android keeps, the photo stays as it is shown`() {
        (1..199).forEach { step -> state.change(listOf(painted(step * 100..step * 100 + 20))) }
        state.undo()
        val back = kept(state)
        assertEquals(state.masks, back.masks)
        assertEquals("all but the photo as it was opened", 2, back.trail.steps.size)
        back.undo()
        assertEquals(start to emptyList<Mask>(), back.draft to back.masks)
        repeat(300) { state.undo() }
        assertEquals("opened is all there is", 1, kept(state).trail.steps.size)
    }

    @Test
    fun `masks are light and colour, too`() {
        state.change(listOf(painted(1..1)))
        assertTrue("it changes nothing yet", state.isPlain && state.isChanged && !state.isOriginal)
        state.change(state.masks.map { it.copy(adjustments = mapOf("exposure" to 1.0)) })
        assertFalse(state.isPlain)
        state.change(brighter)
        state.change(start.turned(1))
        assertEquals("whatever else is done, they stay", 1, state.masks.size)
        state.reset()
        assertTrue(state.masks.isEmpty())
    }

    @Test
    fun `light and colour are steps among those of the crop`() {
        state.change(start.turned(1))
        state.begin()
        (1..20).forEach { state.show(state.colour.with(Setting.EXPOSURE, it / 20.0)) }
        state.end()
        assertTrue(state.isChanged)
        assertFalse(state.isPlain)
        assertEquals(brighter to start.turned(1), state.colour to state.draft)

        state.undo()
        assertEquals("the whole of a drag", Colour.PLAIN to start.turned(1), state.colour to state.draft)
        state.undo()
        assertFalse(state.canUndo)
        repeat(2) { state.redo() }
        assertEquals(brighter, state.colour)

        state.change(start)
        assertTrue("light alone is a change", state.isChanged)
        assertFalse(state.isOriginal)
        state.change(state.colour.with(Setting.EXPOSURE, 0.0))
        assertFalse(state.isChanged)
    }

    private val isNew get() = "\"process\":2" in state.colour.adjustments

    /** Moves the slider of the exposure over these values, as one step. */
    private fun expose(vararg values: Double) {
        state.begin()
        values.forEach { state.show(state.colour.with(Setting.EXPOSURE, it, state.exposing)) }
        state.end()
    }

    @Test
    fun `the first exposure is a new one, also after none was left`() {
        state.editing = 12
        expose(0.5, 1.0)
        assertTrue(isNew)
        expose(0.0)
        assertEquals(Colour.PLAIN, state.colour)
        state.undo()
        assertTrue(isNew)

        val before = EditorState(Step(start, brighter)).also { it.editing = 12 }
        assertFalse("\"process\"" in before.colour.adjustments)
        before.change(before.colour.with(Setting.EXPOSURE, 0.0, before.exposing))
        before.change(before.colour.with(Setting.EXPOSURE, 1.0, before.exposing))
        assertTrue("\"process\":2" in before.colour.adjustments)
    }

    @Test
    fun `an old exposure stays one, whatever else is done and though its slider passes none`() {
        state.goBackTo(Step(start, brighter))
        state.editing = 12
        state.change(state.draft.turned(1))
        state.change(state.colour.with(Setting.CONTRAST, 5.0))
        expose(0.5, 0.0, -0.5)
        assertFalse(isNew)
        assertEquals(-0.5, state.colour[Setting.EXPOSURE], 0.0)
        state.change(listOf(Mask(adjustments = mapOf("exposure" to 1.0))))
        assertFalse(isNew)
    }

    private val lamp = Colour.PLAIN.with(Setting.TEMPERATURE, -60.0)

    @Test
    fun `an edit starts from the light behind the photo only where it asks anew for other light`() {
        state.change(brighter)
        assertEquals("there is none", Base.PICTURE, state.base)
        state.hasLight = true
        state.change(state.colour.with(Setting.CONTRAST, 5.0))
        assertEquals("nothing of that is about light", Base.PICTURE, state.colour.base)
        state.change(state.colour.with(Setting.TEMPERATURE, -10.0))
        assertEquals(Base.LIGHT, state.colour.base)
        state.change(state.colour.with(Setting.TEMPERATURE, 0.0))
        assertEquals("nobody asks any more", Base.PICTURE, state.colour.base)
        state.change(listOf(Mask(adjustments = mapOf("tint" to 9.0))))
        assertEquals("a mask does so for all of it", Base.LIGHT, state.colour.base)
        state.hasLight = false
        state.change(state.colour.with(Setting.TINT, 3.0))
        assertEquals("what it started from stays", Base.LIGHT, state.colour.base)
        state.reset()
        state.change(lamp)
        assertEquals("without the light it would not show", Base.PICTURE, state.colour.base)
    }

    @Test
    fun `other light on the picture stays that, though its slider passes none`() {
        val before = EditorState(Step(start, lamp)).also { it.hasLight = true }
        before.begin()
        listOf(-20.0, 0.0, 30.0).forEach { before.show(before.colour.with(Setting.TEMPERATURE, it)) }
        assertEquals(Base.PICTURE, before.colour.base)
        before.show(before.colour.with(Setting.TEMPERATURE, 0.0))
        before.end()
        before.change(before.colour.with(Setting.TEMPERATURE, 30.0))
        assertEquals("once it was all gone", Base.LIGHT, before.colour.base)
    }

    @Test
    fun `light that comes while other light was asked for is one step, which looks alike`() {
        state.change(lamp.with(Setting.CONTRAST, 9.0))
        state.begin()
        state.show(state.colour.with(Setting.TEMPERATURE, -80.0))
        state.end()
        val before = state.now
        state.hasLight = true
        state.startFromLight()
        assertEquals(before.startingFrom(Base.LIGHT), state.now)
        assertTrue("$state", state.colour[Setting.TEMPERATURE] > -80 && state.colour[Setting.CONTRAST] == 9.0)
        val taken = state.trail
        state.startFromLight()
        assertSame("once", taken, state.trail)
        state.undo()
        assertEquals("an undo leads back", before, state.now)
        val undone = state.trail
        state.startFromLight()
        assertSame("where that was undone, it is not done again", undone, state.trail)
    }

    @Test
    fun `light changes nothing of an edit from before, or of one that asks for none`() {
        val before = EditorState(Step(start, lamp))
        before.change(before.colour.with(Setting.CONTRAST, 5.0))
        state.change(brighter)
        state.goBackTo(Step(start, lamp))
        state.change(state.draft.turned(1))
        for (edited in listOf(before, state, EditorState(Step(start, brighter)))) {
            val trail = edited.trail
            edited.hasLight = true
            edited.startFromLight()
            assertSame(trail, edited.trail)
            val restored = kept(edited)
            restored.startFromLight()
            assertEquals("nor once Android has restored it", trail, restored.trail)
        }
        state.change(Colour.PLAIN)
        state.hasLight = false
        state.change(lamp)
        state.startFromLight()
        assertEquals("but what was set since then", Base.LIGHT, state.colour.base)
    }

    @Test
    fun `where nothing can start from the light, each step starts from the picture`() {
        val lit = lamp.startingFrom(Base.LIGHT)
        val opened = EditorState(Step(start, lit, listOf(Mask(adjustments = mapOf("temperature" to -30.0)))))
        opened.change(opened.colour.with(Setting.CONTRAST, 5.0))
        opened.undo()
        val steps = opened.trail.steps
        opened.leaveLight()
        assertEquals(steps.map { it.startingFrom(Base.PICTURE) }, opened.trail.steps)
        assertTrue("${opened.colour}", opened.colour[Setting.TEMPERATURE] < -60 && opened.canRedo)
        assertTrue(opened.trail.steps.all { it.colour.base == Base.PICTURE })
    }

    @Test
    fun `a server that knows only the old exposure gets no other`() {
        state.editing = 11
        expose(1.0)
        assertEquals(brighter, state.colour)
    }

    @Test
    fun `masks and photo have their exposure in common, and going back changes neither`() {
        state.editing = 12
        val masks = listOf(Mask(adjustments = mapOf("exposure" to 1.0)))
        val old = Step(start, Colour.PLAIN, masks)
        state.change(masks)
        assertTrue(isNew)
        val new = state.now
        state.goBackTo(old)
        assertEquals("as it was, to the pixel", old, state.now.copy(isRestored = false))
        expose(-1.0)
        assertFalse(isNew)
        state.goBackTo(new)
        assertTrue(isNew)
        state.change(emptyList<Mask>())
        assertEquals(Colour.PLAIN, state.colour)
    }

    @Test
    fun `however many steps there are, Android keeps them`() {
        val point = { it: Int -> """{"x":${it * 8}.0,"y":${it * 7 % 255}.0}""" }
        val curve = (0..31).joinToString(",", "[", "]", transform = point)
        val curves = listOf("master", "red", "green", "blue").joinToString(",") { "\"$it\":$curve" }
        state.change(Colour.of("""{"adjustments":{"curves":{$curves}}}"""))
        repeat(250) { state.change(state.colour.with(Setting.CONTRAST, it + 1.0)) }
        val saved = with(EditorState.Saver) { SaverScope { true }.save(state) } as List<*>
        assertTrue("${state.colour.text.length}", state.colour.text.length > 2_000)
        assertTrue("${(saved.last() as ByteArray).size}", (saved.last() as ByteArray).size < 20_000)
        assertEquals(state.colour, checkNotNull(EditorState.Saver.restore(saved)).colour)
    }

    @Test
    fun `going to a step ends a gesture first, and an undo leads on from there`() {
        val level = start.straightenedTo(5.0)
        state.change(start.turned(1))
        state.begin()
        state.show(level)
        state.goTo(1)
        assertEquals(start.turned(1), state.draft)
        assertEquals(
            "the gesture is not lost",
            level,
            state.trail.steps
                .last()
                .draft,
        )
        state.undo()
        assertEquals(start, state.draft)
    }

    @Test
    fun `what is taken back leaves nothing behind`() {
        state.change(start.turned(1))
        val before = state.trail
        state.change(brighter)
        state.begin()
        state.show(Colour.PLAIN.with(Setting.EXPOSURE, 2.0))
        state.takeBack(before)
        assertEquals(before, state.trail)
        assertEquals(Colour.PLAIN, state.colour)
    }

    private fun amount(setting: Setting) = Amount(0.0, "", setting.range, setting.step)

    @Test
    fun `a slider goes in the steps of its setting`() {
        assertEquals(0.35, amount(Setting.EXPOSURE).stepAt(0.362f), 1e-9)
        assertEquals(0.0, amount(Setting.EXPOSURE).stepAt(-0.02f), 0.0)
        assertEquals(-12.0, amount(Setting.TINT).stepAt(-12.4f), 0.0)
        assertEquals(100.0, amount(Setting.EVEN_LIGHT).stepAt(100f), 0.0)
        assertEquals(Setting.entries.takeWhile { it <= Setting.SATURATION }, LIGHT + COLOUR)
        assertEquals(Section.entries, LIGHT_SECTIONS + COLOUR_SECTIONS)
    }

    @Test
    fun `the crop fills the room as far as its shape allows`() {
        val room = Rect(100f, 100f, 500f, 900f)
        val placement = Placement.of(CropBox(1000.0, 0.0, 2000.0, 1000.0), room)
        assertEquals(0.2f, placement.scale)
        assertEquals(Rect(100f, 400f, 500f, 600f), placement.rectOf(CropBox(1000.0, 0.0, 2000.0, 1000.0)))
    }

    @Test
    fun `grain goes by what the crop leaves, and there is none while that changes`() {
        assertNull("without a room", state.grainShape(isCropping = false, zoom))
        state.stage = Rect(0f, 0f, 400f, 300f)
        assertNull("without grain", state.grainShape(isCropping = false, zoom))
        state.change(state.colour.with(Setting.GRAIN, 40.0))
        val whole = checkNotNull(state.grainShape(isCropping = false, zoom))
        assertEquals(400 to 300, whole.width to whole.height)
        assertEquals(25.0 to 50.0, whole.size to whole.roughness)
        assertNull(state.grainShape(isCropping = true, zoom))

        state.change(state.colour.with(Setting.GRAIN, 80.0))
        assertEquals("however strong it is", whole, state.grainShape(isCropping = false, zoom))
        state.change(start.dragged(CropGrip(1, 0), -2000.0, 0.0))
        val half = checkNotNull(state.grainShape(isCropping = false, zoom))
        assertEquals(200 to 300, half.width to half.height)
    }

    @Test
    fun `a server is only asked for the detail it draws`() {
        assertEquals(emptyList<Setting>(), detailOn(0))
        assertEquals(listOf(Setting.TEXTURE, Setting.CLARITY, Setting.DEHAZE, Setting.VIGNETTE), detailOn(1))
        assertEquals(detailOn(1) + Setting.GRAIN, detailOn(2))
        assertEquals(detailOn(2), detailOn(5))
        assertEquals(
            "noise and sharpness come before what comes last",
            detailOn(6).takeLast(2),
            detailOn(2).takeLast(2),
        )
        assertEquals(detailOn(2), detailOn(6) - REFINES.toSet())
    }

    @Test
    fun `the photo stays where it is while a side is dragged over it`() {
        state.stage = Rect(0f, 0f, 400f, 300f)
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
    fun `almost level is level, and there is an end`() {
        assertEquals(0.0, levelled(0.3), 0.0)
        assertEquals(0.0, levelled(-0.39), 0.0)
        assertEquals(-0.5, levelled(-0.46), 0.0)
        assertEquals(12.3, levelled(12.34), 0.0)
        assertEquals(45.0, levelled(80.0), 0.0)
    }
}
