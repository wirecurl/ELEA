package elea.engine

import elea.core.Place
import elea.core.Retouch
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

private const val WIDTH = 400
private const val HEIGHT = 300

class RetouchingTest {
    /** A grey wall with dust around the middle, 8 pixels wide. */
    private val wall =
        ByteArray(WIDTH * HEIGHT * 4) {
            val (x, y) = it / 4 % WIDTH to it / 4 / WIDTH
            if (it % 4 == 3) {
                -1
            } else if (x in 196..203 && y in 146..153) {
                10
            } else {
                100
            }
        }

    private fun spot(from: Place = Place(0.1, 0.0)) =
        RetouchSpot(radius = 0.03, pieces = listOf(RetouchPiece(listOf(Place(0.5, 0.375)), from)))

    private fun ByteArray.cut(part: Part): ByteArray =
        ByteArray(part.width * part.height * 4) {
            val (x, y) = it / 4 % part.width + part.left to it / 4 / part.width + part.top
            this[(y * WIDTH + x) * 4 + it % 4]
        }

    private fun red(
        photo: ByteArray,
        x: Int,
        y: Int,
    ) = photo[(y * WIDTH + x) * 4].toInt()

    @Test
    fun `a spot is drawn from no more of the photo than it needs`() {
        val picture = wall.copyOf()
        checkNotNull(Retouching.of(Retouch(listOf(spot())), WIDTH, HEIGHT)).use { retouching ->
            val told = retouching.needs.sumOf { it.width * it.height }
            assertTrue("$told", told in 1 until WIDTH * HEIGHT / 2)
            // One array for all of them.
            val pixels = ByteArray(retouching.needs.maxOf { it.width * it.height * 4 })
            for (part in retouching.needs) {
                wall.cut(part).copyInto(pixels)
                retouching.tell(part, pixels)
            }
            retouching.draw { part, drawn ->
                for (row in 0 until part.height) {
                    val from = row * part.width * 4
                    drawn.copyInto(picture, ((part.top + row) * WIDTH + part.left) * 4, from, from + part.width * 4)
                }
            }
        }
        assertEquals(10 to 100, red(wall, 200, 150) to red(picture, 200, 150))
        assertEquals("nothing else is touched", 100, red(picture, 20, 20))
        assertTrue(picture.indices.none { it % 4 == 3 && picture[it] != (-1).toByte() })
    }

    @Test
    fun `only what differs from before is drawn anew`() {
        val other = RetouchSpot(radius = 0.02, pieces = listOf(RetouchPiece(listOf(Place(0.1, 0.1)), Place(0.1, 0.0))))
        val both = Retouch(listOf(spot(), other))
        val all = checkNotNull(Retouching.of(both, WIDTH, HEIGHT)).use { it.needs }
        checkNotNull(Retouching.of(both, WIDTH, HEIGHT, before = Retouch(listOf(other)))).use { retouching ->
            assertTrue(retouching.needs.size < all.size)
            assertTrue(retouching.areas.all { it.left > WIDTH / 4 })
        }
        checkNotNull(Retouching.of(Retouch(listOf(other)), WIDTH, HEIGHT, before = both)).use { retouching ->
            assertEquals("nothing is there now", emptyList<Part>(), retouching.needs)
            val (left, top, right, bottom) = retouching.areas.single()
            assertTrue(200 in left until right && 150 in top until bottom)
        }
        checkNotNull(Retouching.of(both, WIDTH, HEIGHT, before = both)).use {
            assertEquals(emptyList<Part>(), it.areas)
        }
    }

    @Test
    fun `where no spot is, nothing is needed or drawn`() {
        checkNotNull(Retouching.of(Retouch(listOf(spot())), WIDTH, HEIGHT, Part(0, 0, 50, 50))).use { retouching ->
            assertEquals(emptyList<Part>(), retouching.needs)
            retouching.draw { part, _ -> error("$part") }
        }
    }

    @Test
    fun `what does not fit is refused`() {
        assertNull(
            "its patch is beyond the photo",
            Retouching.of(Retouch(listOf(spot(Place(0.6, 0.0)))), WIDTH, HEIGHT),
        )
        assertThrows(RuntimeException::class.java) {
            Retouching.of(Retouch(listOf(spot())), WIDTH, HEIGHT, Part(9, 9, 9, 9))
        }
        val retouching = checkNotNull(Retouching.of(Retouch(listOf(spot())), WIDTH, HEIGHT))
        val part = retouching.needs.first()
        assertThrows("too few pixels", RuntimeException::class.java) { retouching.tell(part, ByteArray(8)) }
        assertThrows("not told", RuntimeException::class.java) { retouching.draw { _, _ -> } }
        retouching.close()
        assertThrows("closed", RuntimeException::class.java) { retouching.tell(part, wall.cut(part)) }
    }
}
