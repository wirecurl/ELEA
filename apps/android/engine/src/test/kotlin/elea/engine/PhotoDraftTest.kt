package elea.engine

import elea.core.Area
import elea.core.Perspective
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Tilt
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** That each number gets to the crate and back. What it makes of them is tested there. */
class PhotoDraftTest {
    private val landscape = PhotoSize(4000, 3000)
    private val middle = PhotoDraft(landscape, area = Area(0.25, 0.25, 0.5, 0.5))

    private fun assertBox(
        left: Double,
        top: Double,
        width: Double,
        height: Double,
        actual: CropBox,
    ) = actual.run {
        assertArrayEquals(
            doubleArrayOf(left, top, width, height),
            doubleArrayOf(this.left, this.top, this.width, this.height),
            1e-6,
        )
    }

    @Test
    fun `a saved edit that is only opened stays as it is`() {
        val square = Area(0.25, 0.25, 0.375, 0.5)
        for (saved in listOf(
            PhotoEdit.NONE,
            PhotoEdit(straighten = -2.25, crop = square),
            PhotoEdit(mirrored = true, quarterTurns = 2, straighten = 7.03, crop = Area(0.3, 0.3, 0.3, 0.3)),
            PhotoEdit(quarterTurns = 1, crop = Area(0.25, 0.25, 0.5, 0.375)),
            PhotoEdit(straighten = -2.25, crop = square, perspective = Perspective(vertical = -0.5, horizontal = 10.5)),
        )) {
            assertTrue("$saved", saved.isValid(landscape))
            val edit = PhotoDraft.of(saved, landscape).edit
            assertTrue("$edit is not $saved", edit.isLike(saved))
            assertEquals(saved, edit.copy(crop = saved.crop))
        }
    }

    @Test
    fun `a draft is the same from its numbers`() {
        val perspective = Perspective(20.0, -30.0)
        for (ratio in CropRatio.entries) {
            for (upright in listOf(false, true)) {
                val draft = PhotoDraft(landscape, !upright, 3, -2.3, perspective, middle.area, ratio, upright)
                assertEquals(PhotoDraft.NUMBERS, draft.numbers.size)
                assertEquals(draft, PhotoDraft.of(draft.numbers))
                assertEquals(draft, draft.turned(4))
            }
        }
    }

    @Test
    fun `turns go either way and a flip turns them around`() {
        val turned = middle.copy(straighten = 3.0, area = Area(0.125, 0.25, 0.5, 0.25)).turned(1)
        assertEquals(1, turned.quarterTurns)
        assertEquals(Area(0.5, 0.125, 0.25, 0.5), turned.area)
        assertTrue(turned.upright)
        assertEquals(turned, turned.turned(2).turned(-2))
        val flipped = turned.flipped()
        assertEquals(listOf(true, 3, -3.0), flipped.run { listOf(mirrored, quarterTurns, straighten) })
    }

    @Test
    fun `it is straightened, tilted each way and levelled`() {
        assertEquals(-2.3, middle.straightenedTo(-2.25).straighten, 0.0)
        assertEquals(Perspective(50.0, 0.0), middle.tiltedTo(Tilt.VERTICAL, 50.4).tilt)
        assertEquals(Perspective(0.0, -20.0), middle.tiltedTo(Tilt.HORIZONTAL, -20.0).tilt)
        val tilt = Perspective(30.0, -6.0)
        val levelled = checkNotNull(middle.turned(1).levelled(-2.5, tilt))
        assertEquals(-2.5, levelled.straighten, 0.0)
        assertEquals(tilt, levelled.tilt)
        assertNull(PhotoDraft(PhotoSize(80, 65)).levelled(-2.5, tilt))
    }

    @Test
    fun `each ratio is that of its name, across and upright`() {
        val sides =
            mapOf(
                CropRatio.FREE to 4 / 3.0,
                CropRatio.ORIGINAL to 4 / 3.0,
                CropRatio.SQUARE to 1.0,
                CropRatio.FOUR_TO_THREE to 4 / 3.0,
                CropRatio.THREE_TO_TWO to 3 / 2.0,
                CropRatio.SIXTEEN_TO_NINE to 16 / 9.0,
            )
        for (ratio in CropRatio.entries) {
            val kept = checkNotNull(middle.with(ratio))
            assertEquals(ratio, kept.ratio)
            assertEquals(sides.getValue(ratio), kept.crop.width / kept.crop.height, 1e-9)
            val near = if (ratio.ordinal < CropRatio.SQUARE.ordinal) CropRatio.FOUR_TO_THREE else ratio
            assertEquals(near, kept.nearRatio())
        }
        val upright = checkNotNull(middle.with(CropRatio.SIXTEEN_TO_NINE)?.with(upright = true))
        assertEquals(9 / 16.0, upright.crop.width / upright.crop.height, 1e-9)
        assertNull(PhotoDraft(landscape, area = Area(0.0, 0.0, 0.8, 1.0)).nearRatio())
        val small = PhotoDraft(PhotoSize(90, 64))
        assertNull(small.with(CropRatio.SIXTEEN_TO_NINE))
        assertNotNull(small.with(CropRatio.SQUARE))
    }

    @Test
    fun `its crop is dragged by each side, moved and zoomed`() {
        assertBox(600.0, 1050.0, 2400.0, 1200.0, middle.dragged(CropGrip(-1, -1), -400.0, 300.0).crop)
        assertBox(1000.0, 750.0, 2100.0, 1500.0, middle.dragged(CropGrip(1, 0), 100.0, 999.0).crop)
        assertBox(1050.0, 550.0, 2000.0, 1500.0, middle.moved(50.0, -200.0).crop)
        val near = PhotoDraft(landscape).zoomed(2.0, 1000.0, 3000.0)
        assertBox(500.0, 1500.0, 2000.0, 1500.0, near.crop)
        assertEquals(Area(0.125, 0.5, 0.5, 0.5), near.edit.crop)
    }

    @Test
    fun `numbers that are no draft are refused`() {
        for (broken in listOf(
            DoubleArray(12),
            middle.numbers.also { it[4] = 6.0 },
            middle.numbers.also { it[3] = -1.0 },
        )) {
            assertThrows(RuntimeException::class.java) { Native.draftCrop(broken) }
        }
    }
}
