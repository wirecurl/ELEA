package elea.core

import elea.core.CropRatio.ORIGINAL
import elea.core.CropRatio.SIXTEEN_TO_NINE
import elea.core.CropRatio.SQUARE
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class PhotoDraftTest {
    private val landscape = PhotoSize(4000, 3000)
    private val portrait = PhotoSize(3000, 4000)
    private val middle = Area(0.25, 0.25, 0.5, 0.5)

    private fun assertValid(draft: PhotoDraft) = assertTrue("$draft: ${draft.edit}", draft.edit.isValid(draft.size))

    private fun assertBox(
        left: Double,
        top: Double,
        width: Double,
        height: Double,
        actual: CropBox,
    ) {
        assertEquals(left, actual.left, 1e-6)
        assertEquals(top, actual.top, 1e-6)
        assertEquals(width, actual.width, 1e-6)
        assertEquals(height, actual.height, 1e-6)
    }

    @Test
    fun `turning takes the crop along and ends where it began`() {
        val draft = PhotoDraft(landscape, straighten = 3.0, area = Area(0.125, 0.25, 0.5, 0.25))
        val once = draft.turned(1)
        assertEquals(1, once.quarterTurns)
        assertEquals(Area(0.5, 0.125, 0.25, 0.5), once.area)
        assertEquals(draft, once.turned(3))
        assertEquals(draft.turned(3), draft.turned(-1))
        assertTrue(once.edit.isLike(draft.edit.turnedBy(1)))
    }

    @Test
    fun `mirroring flips what is shown, also of a turned photo`() {
        val turned = PhotoDraft(landscape, straighten = 3.0, area = Area(0.125, 0.25, 0.5, 0.25)).turned(1)
        val flipped = turned.flipped()
        assertTrue(flipped.mirrored)
        assertEquals(3, flipped.quarterTurns)
        assertEquals(-3.0, flipped.straighten, 0.0)
        for ((p, q) in listOf(0.0 to 0.0, 700.0 to 1900.0)) {
            val (x, y) = turned.edit.projection(landscape).point(p, q)
            val (flippedX, flippedY) = flipped.edit.projection(landscape).point(p, q)
            assertEquals(turned.frame.width - x, flippedX, 1e-6)
            assertEquals(y, flippedY, 1e-6)
        }
        assertEquals(turned, flipped.flipped())
    }

    @Test
    fun `levelling is what each of its numbers does by hand, unless the photo is too small for it`() {
        val turned = PhotoDraft(landscape, area = middle).turned(1).flipped()
        val by = Perspective(vertical = 30.0, horizontal = -6.0)
        val levelled = turned.levelled(-2.5, by)
        val byHand = turned.tiltedTo(Tilt.VERTICAL, 30.0).tiltedTo(Tilt.HORIZONTAL, -6.0).straightenedTo(-2.5)
        assertEquals(byHand, levelled)
        assertEquals(by, levelled?.tilt)
        assertNull(PhotoDraft(PhotoSize(80, 65)).levelled(-2.5, by))
    }

    @Test
    fun `four turns and two flips show the photo as it is`() {
        val round = (1..4).fold(PhotoDraft(landscape)) { draft, _ -> draft.turned(1) }
        assertEquals(PhotoEdit.NONE, round.flipped().flipped().edit)
    }

    /** What a draft is after some steps, as another program found it from the model of a camera. */
    @Serializable
    private class Case(
        val width: Int,
        val height: Int,
        val edit: PhotoEdit,
        val steps: List<TakenStep>,
        val result: PhotoEdit,
    )

    @Serializable
    private class Cases(
        val drafts: List<Case>,
    )

    @Serializable
    private class Drag(
        val grip: List<Int>,
        val by: List<Double>,
    )

    /** One of them. */
    @Serializable
    private class TakenStep(
        val vertical: Double? = null,
        val horizontal: Double? = null,
        val straighten: Double? = null,
        val turn: Int? = null,
        val mirror: Boolean? = null,
        val ratio: String? = null,
        val drag: Drag? = null,
    )

    private fun PhotoDraft.after(step: TakenStep): PhotoDraft {
        step.vertical?.let { return tiltedTo(Tilt.VERTICAL, it) }
        step.horizontal?.let { return tiltedTo(Tilt.HORIZONTAL, it) }
        step.straighten?.let { return straightenedTo(it) }
        step.turn?.let { return turned(it) }
        step.mirror?.let { return flipped() }
        step.ratio?.let { name ->
            val ratio = mapOf("original" to ORIGINAL, "square" to SQUARE, "16:9" to SIXTEEN_TO_NINE).getValue(name)
            return checkNotNull(with(ratio))
        }
        val (grip, by) = checkNotNull(step.drag).let { it.grip to it.by }
        return if (grip == listOf(0, 0)) moved(by[0], by[1]) else dragged(CropGrip(grip[0], grip[1]), by[0], by[1])
    }

    @Test
    fun `a photo in perspective is cut as the shared cases say`() {
        val cases = Json.decodeFromString<Cases>(File("../../../crates/protocol/crop-cases.json").readText()).drafts
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            val start = PhotoDraft.of(case.edit, PhotoSize(case.width, case.height))
            val draft = case.steps.fold(start) { draft, step -> draft.after(step) }
            assertValid(draft)
            assertTrue("${case.edit}: ${draft.edit} is not ${case.result}", draft.edit.isLike(case.result))
        }
    }

    @Test
    fun `a tilt goes by what the photo shows`() {
        for (draft in (0..3).map { PhotoDraft(landscape).turned(it) }.flatMap { listOf(it, it.flipped()) }) {
            val tilted = draft.tiltedTo(Tilt.VERTICAL, 50.4).tiltedTo(Tilt.HORIZONTAL, -20.0)
            assertEquals(Perspective(50.0, -20.0), tilted.tilt)
            assertEquals(Perspective(-20.0, -50.0), tilted.turned(1).tilt)
            assertEquals(Perspective(50.0, 20.0), tilted.flipped().tilt)
            val (middle, height) = draft.frame.width / 2.0 to draft.frame.height.toDouble()
            val source = tilted.edit.source(landscape)
            assertTrue("it leans back: larger above", source.enlargement(middle, 100.0) < 0.95)
            assertTrue(source.enlargement(middle, height - 100) > 1.05)
            assertEquals(draft.edit, tilted.tiltedTo(Tilt.VERTICAL, 0.0).tiltedTo(Tilt.HORIZONTAL, 0.0).edit)
        }
        assertEquals(100.0, PhotoDraft(landscape).tiltedTo(Tilt.HORIZONTAL, 500.0).tilt.horizontal, 0.0)
    }

    @Test
    fun `a photo in perspective is zoomed as far as there is something of it`() {
        val tilted = PhotoDraft(landscape).tiltedTo(Tilt.VERTICAL, 60.0)
        val near = tilted.zoomed(3.0, 500.0, 400.0)
        assertValid(near)
        assertEquals(tilted.crop.width / 3, near.crop.width, 1e-6)
        assertEquals(
            tilted.edit.crop.width,
            near
                .zoomed(0.1, 500.0, 400.0)
                .edit.crop.width,
            1e-6,
        )
    }

    @Test
    fun `an edit goes on where it was saved`() {
        val edit = PhotoEdit(true, 1, 4.0, Area(0.3, 0.3, 0.3, 0.3))
        val draft = PhotoDraft.of(edit, landscape)
        assertTrue(draft.edit.isLike(edit))
        assertTrue("0.3 of 3000 is less than 0.3 of 4000", draft.upright)
        assertEquals(CropRatio.FREE, draft.ratio)
    }

    @Test
    fun `straightening cuts the empty corners away and gives them back`() {
        val tilted = PhotoDraft(landscape).straightenedTo(5.0)
        // The largest crop of the same shape: 1 / (cos 5° + 4/3 sin 5°).
        assertEquals(0.89896, tilted.edit.crop.width, 1e-4)
        assertValid(tilted)
        assertEquals(PhotoEdit.NONE, tilted.straightenedTo(0.0).edit)
    }

    @Test
    fun `straightening moves a crop out of a corner that turned away without shrinking it`() {
        val draft = PhotoDraft(landscape, area = Area(0.0, 0.0, 0.2, 0.2)).straightenedTo(20.0)
        assertEquals(0.2, draft.edit.crop.width, 1e-9)
        assertTrue(draft.edit.crop.left > 0)
        assertValid(draft)
        val inside = PhotoDraft(landscape, area = Area(0.4, 0.4, 0.2, 0.2)).straightenedTo(10.0)
        assertEquals(0.4, inside.edit.crop.left, 1e-9)
    }

    @Test
    fun `straightening goes in tenths of a degree and stays in range`() {
        val draft = PhotoDraft(landscape)
        assertEquals(1.2, draft.straightenedTo(1.2345).straighten, 0.0)
        assertEquals(45.0, draft.straightenedTo(90.0).straighten, 0.0)
        assertEquals(-45.0, draft.straightenedTo(-90.0).straighten, 0.0)
        assertEquals("no -0.0", draft, draft.straightenedTo(-0.01))
    }

    @Test
    fun `straightening stops where a small photo would be cut to less than 64 pixels`() {
        val draft = PhotoDraft(PhotoSize(80, 80)).straightenedTo(45.0)
        assertTrue("${draft.straighten}", draft.straighten > 5 && draft.straighten < 45)
        assertValid(draft)
        assertEquals(0.0, PhotoDraft(PhotoSize(900, 40)).straightenedTo(10.0).straighten, 0.0)
    }

    @Test
    fun `the crop fits photos of all shapes at every angle, turned or not`() {
        for (size in listOf(landscape, portrait, PhotoSize(23216, 2700), PhotoSize(301, 299))) {
            for (area in listOf(Area.WHOLE, Area(0.7, 0.0, 0.3, 0.9))) {
                for (step in -18..18) {
                    val draft = PhotoDraft(size, area = area)
                    assertValid(draft.straightenedTo(step * 2.5))
                    assertValid(draft.turned(1).straightenedTo(step * 2.5))
                }
            }
        }
    }

    @Test
    fun `a ratio is kept across or upright, also when the photo is turned`() {
        val ratios =
            mapOf(
                CropRatio.ORIGINAL to 4 / 3.0,
                CropRatio.SQUARE to 1.0,
                CropRatio.FOUR_TO_THREE to 4 / 3.0,
                CropRatio.THREE_TO_TWO to 3 / 2.0,
                CropRatio.SIXTEEN_TO_NINE to 16 / 9.0,
            )

        fun shape(draft: PhotoDraft?) = checkNotNull(draft).crop.let { it.width / it.height }
        for ((ratio, expected) in ratios) {
            assertEquals(expected, shape(PhotoDraft(landscape).with(ratio)), 1e-9)
            val upright = checkNotNull(PhotoDraft(portrait).with(ratio))
            assertEquals(1 / expected, shape(upright), 1e-9)
            assertEquals(expected, shape(upright.with(upright = false)), 1e-9)
            assertEquals(1 / expected, shape(PhotoDraft(landscape).with(ratio)?.turned(1)), 1e-9)
        }
    }

    @Test
    fun `trying ratios one after the other loses nothing`() {
        val tried =
            listOf(CropRatio.SQUARE, CropRatio.SIXTEEN_TO_NINE, CropRatio.FREE)
                .fold(PhotoDraft(landscape)) { draft, ratio -> checkNotNull(draft.with(ratio)) }
        assertEquals(PhotoEdit.NONE, tried.edit)
    }

    @Test
    fun `a photo too small for a ratio does not get it`() {
        val small = PhotoDraft(PhotoSize(90, 64))
        assertNull(small.with(CropRatio.SIXTEEN_TO_NINE))
        assertNotNull(small.with(CropRatio.SQUARE))
        val grown = PhotoDraft(landscape, area = Area(0.5, 0.5, 0.016, 0.022)).with(CropRatio.SIXTEEN_TO_NINE)
        assertValid(checkNotNull(grown))
    }

    @Test
    fun `corners and sides are dragged`() {
        val draft = PhotoDraft(landscape, area = middle)
        assertBox(600.0, 1050.0, 2400.0, 1200.0, draft.dragged(CropGrip(-1, -1), -400.0, 300.0).crop)
        assertBox(1000.0, 750.0, 2100.0, 1500.0, draft.dragged(CropGrip(1, 0), 100.0, 999.0).crop)
    }

    @Test
    fun `a crop stops at the edge of the photo and slides along it`() {
        val draft = PhotoDraft(landscape, area = middle).dragged(CropGrip(1, 1), 5000.0, 100.0)
        assertBox(1000.0, 750.0, 3000.0, 1600.0, draft.crop)
        assertBox(1000.0, 550.0, 3000.0, 1600.0, draft.moved(50.0, -200.0).crop)
    }

    @Test
    fun `a crop never turns inside out or below 64 pixels`() {
        val crop = PhotoDraft(landscape, area = middle).dragged(CropGrip(-1, 1), 9000.0, -9000.0).crop
        assertEquals(64.0, crop.width, 1e-6)
        assertEquals(64.0, crop.height, 1e-6)
    }

    @Test
    fun `dragging keeps a chosen ratio with the opposite corner in place`() {
        val draft = checkNotNull(PhotoDraft(landscape, area = middle).with(CropRatio.SQUARE))
        val before = draft.crop
        val after = draft.dragged(CropGrip(-1, -1), 300.0, 100.0).crop
        assertBox(before.left + 100, before.top + 100, before.width - 100, before.height - 100, after)
    }

    @Test
    fun `zooming keeps the point under the fingers`() {
        val crop = PhotoDraft(landscape).zoomed(2.0, 1000.0, 3000.0).crop
        assertBox(500.0, 1500.0, 2000.0, 1500.0, crop)
    }

    @Test
    fun `zooming out ends at the edges and zooming in at 64 pixels`() {
        val draft = PhotoDraft(landscape, area = Area(0.0, 0.0, 0.5, 0.5))
        assertBox(0.0, 0.0, 4000.0, 3000.0, draft.zoomed(0.1, 500.0, 500.0).crop)
        val closest = draft.zoomed(1000.0, 500.0, 500.0)
        assertEquals(64.0, closest.crop.height, 1e-6)
        assertValid(closest)
        assertEquals(closest.crop.height, closest.zoomed(2.0, 500.0, 500.0).crop.height, 1e-6)
    }

    @Test
    fun `a crop stays inside a straightened photo wherever it goes`() {
        val start = PhotoDraft(landscape, area = middle).straightenedTo(12.0)
        val ways = listOf(900.0 to -700.0, -5000.0 to 5000.0, 40.0 to 3000.0)
        for (draft in listOf(start, checkNotNull(start.with(CropRatio.THREE_TO_TWO)))) {
            for ((x, y) in ways) {
                for (grip in listOf(CropGrip(-1, -1), CropGrip(1, -1), CropGrip(0, 1), CropGrip(-1, 0))) {
                    assertValid(draft.dragged(grip, x, y))
                }
                assertValid(draft.moved(x, y))
                assertValid(draft.zoomed(0.3, x, y))
                assertValid(draft.zoomed(3.0, x, y))
            }
        }
    }

    @Test
    fun `tells the ratio a free crop comes by`() {
        assertEquals(CropRatio.FOUR_TO_THREE, PhotoDraft(landscape).nearRatio())
        assertEquals(CropRatio.SQUARE, PhotoDraft(landscape, area = Area(0.0, 0.0, 0.75, 1.0)).nearRatio())
        assertEquals(CropRatio.THREE_TO_TWO, PhotoDraft(portrait, area = Area(0.0, 0.0, 0.5, 0.5625)).nearRatio())
        assertNull(PhotoDraft(landscape, area = Area(0.0, 0.0, 0.8, 1.0)).nearRatio())
    }
}
