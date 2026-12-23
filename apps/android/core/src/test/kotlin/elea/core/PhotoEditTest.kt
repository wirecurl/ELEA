package elea.core

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class PhotoEditTest {
    @Serializable
    private class Case(
        val width: Int,
        val height: Int,
        val edit: PhotoEdit,
        val result: Result,
        val points: List<Point>,
    ) {
        val size get() = PhotoSize(width, height)
    }

    @Serializable
    private class Result(
        val width: Int,
        val height: Int,
    )

    /** A pixel of the picture, and the point of the photo that its centre shows. */
    @Serializable
    private class Point(
        val pixel: List<Int>,
        val shows: List<Double>,
    )

    private val cases =
        Json.decodeFromString<List<Case>>(File("../../../crates/protocol/edit-cases.json").readText())

    private val landscape = PhotoSize(4000, 3000)

    private fun cropped(
        left: Double,
        top: Double,
        width: Double,
        height: Double,
    ) = PhotoEdit(crop = Area(left, top, width, height))

    private fun assertNear(
        expected: Area,
        actual: Area,
    ) {
        assertEquals(expected.left, actual.left, 1e-9)
        assertEquals(expected.top, actual.top, 1e-9)
        assertEquals(expected.width, actual.width, 1e-9)
        assertEquals(expected.height, actual.height, 1e-9)
    }

    @Test
    fun `pictures have the size the server gives them`() {
        assertTrue(cases.isNotEmpty())
        for (case in cases) {
            assertEquals("${case.edit}", PhotoSize(case.result.width, case.result.height), case.edit.sizeOf(case.size))
        }
    }

    @Test
    fun `each pixel shows the point the server draws there`() {
        for (case in cases) {
            val (a, b, c, d) = case.edit.matrix(case.size)
            val (x, y) = case.edit.matrix(case.size).drop(4)
            val crop = case.edit.cropOf(case.size.turned(case.edit.quarterTurns))
            for (point in case.points) {
                val across = crop.left + point.pixel[0] + 0.5 - x
                val down = crop.top + point.pixel[1] + 0.5 - y
                val scale = a * d - b * c
                // Beyond the edge its outermost pixels are repeated.
                val p = ((across * d - down * c) / scale).coerceIn(0.5, case.width - 0.5)
                val q = ((down * a - across * b) / scale).coerceIn(0.5, case.height - 0.5)
                assertEquals("${case.edit}", point.shows[0], p, 0.01)
                assertEquals("${case.edit}", point.shows[1], q, 0.01)
            }
        }
    }

    @Test
    fun `only finite numbers in their ranges are valid`() {
        assertTrue(PhotoEdit.NONE.isValid(landscape))
        assertTrue("0.1 + 0.9 may be a hair above 1", cropped(0.1, 0.2, 0.9, 0.8).isValid(landscape))
        for (number in listOf(Double.NaN, Double.POSITIVE_INFINITY, Double.NEGATIVE_INFINITY)) {
            assertFalse(cropped(number, 0.0, 0.5, 0.5).isValid(landscape))
            assertFalse(cropped(0.0, number, 0.5, 0.5).isValid(landscape))
            assertFalse(cropped(0.0, 0.0, number, 0.5).isValid(landscape))
            assertFalse(cropped(0.0, 0.0, 0.5, number).isValid(landscape))
            assertFalse(PhotoEdit(straighten = number).isValid(landscape))
        }
        assertFalse(cropped(-0.01, 0.0, 0.5, 0.5).isValid(landscape))
        assertFalse(cropped(0.0, 0.6, 0.5, 0.5).isValid(landscape))
        assertFalse(cropped(0.0, 0.0, 0.0, 0.5).isValid(landscape))
        assertFalse(PhotoEdit(quarterTurns = 4).isValid(landscape))
        assertFalse(cropped(0.45, 0.45, 0.1, 0.1).copy(straighten = 45.1).isValid(landscape))
    }

    @Test
    fun `a crop keeps 64 pixels of a side or all of a shorter one`() {
        assertTrue(cropped(0.0, 0.0, 0.064, 0.5).isValid(PhotoSize(1000, 1000)))
        assertFalse(cropped(0.0, 0.0, 0.06, 0.5).isValid(PhotoSize(1000, 1000)))
        assertTrue(cropped(0.0, 0.0, 0.064, 1.0).isValid(PhotoSize(1000, 40)))
        assertFalse(cropped(0.0, 0.0, 0.064, 0.5).isValid(PhotoSize(1000, 40)))
        val turned = cropped(0.0, 0.0, 1.0, 0.064).copy(quarterTurns = 1)
        assertTrue(turned.isValid(PhotoSize(1000, 40)))
        assertFalse(turned.isValid(PhotoSize(500, 40)))
    }

    @Test
    fun `a straightened crop stays clear of the corners that turned away`() {
        assertFalse(PhotoEdit(straighten = 5.0).isValid(landscape))
        val largest = 0.89
        val start = (1 - largest) / 2
        assertTrue(cropped(start, start, largest, largest).copy(straighten = 5.0).isValid(landscape))
        assertFalse(cropped(0.0, start, largest, largest).copy(straighten = 5.0).isValid(landscape))
    }

    @Test
    fun `turning goes on from the edit`() {
        val edit = PhotoEdit(mirrored = true, straighten = 3.0, crop = Area(0.1, 0.2, 0.3, 0.4))
        val once = edit.turnedBy(1)
        assertEquals(1, once.quarterTurns)
        assertNear(Area(0.4, 0.1, 0.4, 0.3), once.crop)
        assertTrue(edit.isLike(edit.turnedBy(4)))
        assertTrue(edit.turnedBy(3).isLike(edit.turnedBy(-1)))
        assertEquals(3, edit.turnedBy(3).turnsFrom(edit))
        assertEquals(0, edit.turnsFrom(edit))
        assertNull(edit.copy(straighten = 3.1).turnsFrom(edit))
    }

    @Test
    fun `an edit goes on from the picture of another that shows all of the photo`() {
        val part = Area(0.2, 0.3, 0.1, 0.25)
        for (mirrored in listOf(false, true)) {
            for (quarters in 0..3) {
                val first = PhotoEdit(mirrored, quarters)
                for (edit in listOf(PhotoEdit(false, 1, 4.0, part), PhotoEdit(true, 2, -7.0, part))) {
                    val rest = checkNotNull(edit.after(first))
                    val shown = first.placeOf(part, landscape)
                    assertNear(edit.placeOf(part, landscape), rest.placeOf(shown, first.sizeOf(landscape)))
                }
            }
        }
        assertNull("what is cut away is not there", PhotoEdit.NONE.after(PhotoEdit(crop = part)))
        assertNull(PhotoEdit.NONE.after(PhotoEdit(straighten = 2.0)))
    }

    @Test
    fun `a place in the picture leads back to its part of the photo`() {
        val area = Area(0.2, 0.3, 0.1, 0.25)
        for (mirrored in listOf(false, true)) {
            for (quarters in 0..3) {
                val edit = PhotoEdit(mirrored, quarters, 7.5, Area(0.2, 0.1, 0.6, 0.7))
                assertNear(area, edit.partAt(edit.placeOf(area, landscape), landscape))
            }
        }
        assertNear(Area(0.45, 0.2, 0.25, 0.1), PhotoEdit(quarterTurns = 1).placeOf(area, landscape))
        assertNear(Area(0.7, 0.3, 0.1, 0.25), PhotoEdit(mirrored = true).placeOf(area, landscape))
    }

    @Test
    fun `the file says how large the photo is unless it has another shape`() {
        val preview = PhotoSize(2048, 1536)
        assertEquals(landscape, photoSizeOf(landscape, preview))
        assertEquals("as displayed", landscape, photoSizeOf(PhotoSize(3000, 4000), preview))
        assertEquals(preview, photoSizeOf(PhotoSize(4000, 2000), preview))
        assertEquals(preview, photoSizeOf(null, preview))
        assertEquals(preview, photoSizeOf(PhotoSize(0, 0), preview))
    }
}
