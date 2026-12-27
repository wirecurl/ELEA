package elea.engine

import elea.core.Place
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

private const val WIDTH = 400
private const val HEIGHT = 200

class SpotsTest {
    /** A wall, darker in its left half, with a speck of dust on the right one. */
    private val wall =
        ByteArray(WIDTH * HEIGHT * 4) {
            val (x, y) = it / 4 % WIDTH to it / 4 / WIDTH
            when {
                it % 4 == 3 -> -1
                x in 297..303 && y in 97..103 -> 10
                x < 200 -> 60
                else -> 120
            }
        }

    /** What is left of [left] parts of the photo. */
    private fun cropped(left: Double) =
        """{"mirrored":false,"quarterTurns":0,"straighten":0.0,""" +
            """"crop":{"left":$left,"top":0.0,"width":${1 - left},"height":1.0}}"""

    private fun finder() = Finder(wall, WIDTH, HEIGHT, WIDTH * 10, HEIGHT * 10)

    private fun piece(
        from: Place,
        vararg points: Place,
    ) = RetouchPiece(points.toList(), from)

    private val long =
        RetouchSpot(
            radius = 0.01,
            pieces =
                listOf(
                    piece(Place(0.0, 0.1), Place(0.2, 0.2), Place(0.3, 0.2)),
                    piece(Place(0.0, 0.05), Place(0.3, 0.2), Place(0.4, 0.2)),
                ),
        )

    @Test
    fun `sizes lead to radii and back`() {
        assertEquals(0.002 to 0.05, spotRadiusOf(SPOT_SIZES.start) to spotRadiusOf(SPOT_SIZES.endInclusive))
        assertEquals(NEW_SPOT_SIZE, RetouchSpot(spotRadiusOf(NEW_SPOT_SIZE), pieces = emptyList()).size, 1e-9)
    }

    @Test
    fun `the pieces of a spot are one stroke`() {
        assertEquals(listOf(Place(0.2, 0.2), Place(0.3, 0.2), Place(0.4, 0.2)), long.stroke)
        assertEquals(2, long.sources.size)
        assertEquals(
            0.25,
            long.sources
                .last()
                .first()
                .y,
            1e-9,
        )
        assertEquals("one line around it", 1, long.stroke.outline(0.01).size)
    }

    @Test
    fun `a mark is where something of the spot is left`() {
        val spots = listOf(long, long.copy(pieces = listOf(piece(Place(0.0, 0.1), Place(0.8, 0.2)))))
        val (first, second) = spots.marks(cropped(0.0), WIDTH, HEIGHT)
        assertEquals(0.3, checkNotNull(first).place.x, 0.01)
        assertEquals(SpotMark(Place(0.8, 0.2), Place(0.8, 0.2 + 0.1)), second)
        assertEquals(listOf(null, second), spots.marks(cropped(0.5), WIDTH, HEIGHT))
        assertEquals(emptyList<SpotMark>(), emptyList<RetouchSpot>().marks(cropped(0.0), WIDTH, HEIGHT))
    }

    @Test
    fun `a stroke stays in the photo, and ends when that takes no more`() {
        val path = listOf(Place(-0.2, 0.1), Place(0.2, 0.1))
        val stroke = checkNotNull(spotStroke(path, 0.01, listOf(long), listOf(path), WIDTH, HEIGHT))
        assertEquals(0.0, stroke.first().x, 1e-9)
        assertNull(spotStroke(path, 0.01, List(60) { long }, List(40) { path }, WIDTH, HEIGHT))
    }

    @Test
    fun `a stroke and its source stop at the edge`() {
        assertEquals(Place(0.0, 0.2), long.stroke.movedBy(Place(-0.9, 0.0), WIDTH, HEIGHT).first())
        val lower = checkNotNull(long.withSourceMoved(Place(0.0, 9.0), WIDTH, HEIGHT))
        assertTrue(lower.sources.flatten().all { it.y <= 0.5 })
        assertEquals("what it covers stays", long.stroke, lower.stroke)
        assertNull("too close", long.withSourceMoved(Place(0.0, -0.045), WIDTH, HEIGHT))
    }

    @Test
    fun `a photo has only so many spots`() {
        assertTrue(listOf(long).areValid(WIDTH, HEIGHT))
        assertFalse(List(101) { long }.areValid(WIDTH, HEIGHT))
        assertFalse(
            "beyond the photo",
            listOf(long.copy(pieces = listOf(piece(Place(0.9, 0.0), Place(0.5, 0.1))))).areValid(WIDTH, HEIGHT),
        )
    }

    @Test
    fun `finds what fits, and says when something does not`() =
        finder().use { finder ->
            val dust = listOf(Place(0.75, 0.25))
            val found = checkNotNull(finder.find(dust, 0.02, emptyList()))
            assertTrue("$found", found.misfit < POOR)
            assertTrue("from the lighter half", found.pieces.single().run { points.single().x + from.x } > 0.5)
            val spot = RetouchSpot(0.02, pieces = found.pieces)
            assertEquals(found.misfit, checkNotNull(finder.look(spot, emptyList())).misfit, 1e-9)
            val dark = spot.copy(pieces = listOf(piece(Place(-0.5, 0.0), dust.single())))
            assertTrue(checkNotNull(finder.look(dark, emptyList())).misfit >= POOR)
            val patch = found.pieces.single().run { Place(points.single().x + from.x, points.single().y + from.y) }
            val over = spot.copy(pieces = listOf(piece(Place(0.0, 0.1), patch)))
            assertNull("it shows what the other hides", finder.look(spot, listOf(over)))
            assertNotNull(finder.find(dust, 0.02, listOf(spot)))
        }

    @Test
    fun `pixels have to be those of the picture, and a finder that is closed is gone`() {
        assertThrows(RuntimeException::class.java) { Finder(ByteArray(8), WIDTH, HEIGHT, WIDTH, HEIGHT) }
        val finder = finder().also { it.close() }
        assertThrows(RuntimeException::class.java) { finder.find(listOf(Place(0.5, 0.2)), 0.02, emptyList()) }
    }
}
