package elea.store

import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class TileTest {
    @Test
    fun `a tile and its number name each other`() {
        val last = (1 shl 19) - 1
        val tiles = listOf(Tile(0, 0, 0), Tile(1, 1, 0), Tile(1, 0, 1), Tile(19, last, last), Tile(19, 0, last))
        assertEquals(tiles, tiles.map { Tile.of(it.key) })
        assertEquals("19/0/$last", tiles.last().path)
    }

    @Test
    fun `there are no tiles beyond the map`() {
        val beyond = listOf(Triple(20, 0, 0), Triple(-1, 0, 0), Triple(1, 2, 0), Triple(1, 0, -1), Triple(0, 0, 1))
        for ((z, x, y) in beyond) {
            assertThrows("$z/$x/$y", IllegalArgumentException::class.java) { Tile(z, x, y) }
        }
    }
}
