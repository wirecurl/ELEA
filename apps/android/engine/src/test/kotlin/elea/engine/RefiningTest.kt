package elea.engine

import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.math.abs

private const val BYTES = 4
private const val MOST =
    """{"sharpness": {"amount": 100, "radius": 3, "protection": 0}, "noise": 100, "colorNoise": 100}"""

class RefiningTest {
    @Serializable
    private data class Cases(
        val scene: Scene,
        val cases: List<Case>,
    )

    @Serializable
    private data class Scene(
        val field: Int,
        val width: Int,
        val height: Int,
        val areas: List<Area>,
    )

    @Serializable
    private data class Area(
        val name: String,
        val left: Int,
        val top: Int,
        val width: Int,
        val height: Int,
        val colors: List<List<Int>>,
    )

    @Serializable
    private data class Case(
        val name: String,
        val sharpness: Double,
        val radius: Double,
        val protection: Double,
        val noise: Double,
        val colorNoise: Double,
        val scale: Double,
        val pixels: List<List<List<Int>>>,
    ) {
        val adjustments
            get() =
                """{"sharpness": {"amount": $sharpness, "radius": $radius, "protection": $protection},""" +
                    """"noise": $noise, "colorNoise": $colorNoise}"""
    }

    private val shared = Json.decodeFromString<Cases>(File("../../../crates/detail/cases.json").readText())

    private class Photo(
        val width: Int,
        val height: Int,
        val pixels: ByteArray,
    ) {
        val whole = Part(0, 0, width, height)

        fun at(
            x: Int,
            y: Int,
        ) = List(3) { pixels[(y * width + x) * BYTES + it].toInt() and 0xFF }

        fun cut(part: Part): Photo {
            val cut = ByteArray(part.width * part.height * BYTES)
            for (row in 0 until part.height) {
                val from = ((part.top + row) * width + part.left) * BYTES
                pixels.copyInto(cut, row * part.width * BYTES, from, from + part.width * BYTES)
            }
            return Photo(part.width, part.height, cut)
        }
    }

    /** The scene with each of its pixels so many [times] across and down. */
    private fun Scene.photo(times: Int = 1): Photo {
        val pixels = ByteArray(width * times * height * times * BYTES) { -1 }
        for (index in 0 until pixels.size / BYTES) {
            val (x, y) = index % (width * times) / times to index / (width * times) / times
            val area = areas.last { x in it.left until it.left + it.width && y in it.top until it.top + it.height }
            val colour = area.colors[(x / field + y / field) % 2]
            colour.forEachIndexed { channel, value -> pixels[index * BYTES + channel] = value.toByte() }
        }
        return Photo(width * times, height * times, pixels)
    }

    private fun Photo.refined(
        adjustments: String,
        scale: Double = 1.0,
        part: Part = whole,
    ): Photo =
        checkNotNull(Refining.of(adjustments, width, height, scale)).use {
            Photo(part.width, part.height, it.draw(part, cut(it.needs(part)).pixels))
        }

    @Test
    fun `draws as everywhere`() {
        val photo = shared.scene.photo()
        assertTrue(shared.cases.size > 5)
        for (case in shared.cases) {
            val drawn = photo.refined(case.adjustments, case.scale)
            for ((place, expected) in case.pixels) {
                val colour = drawn.at(place[0], place[1])
                // Other processors round otherwise.
                val isSo = colour.zip(expected).all { (one, other) -> abs(one - other) <= 1 }
                assertTrue("${case.name} at $place: $colour, not $expected", isSo)
            }
            assertTrue(drawn.pixels.filterIndexed { index, _ -> index % BYTES == 3 }.all { it == (-1).toByte() })
        }
    }

    @Test
    fun `a part is drawn from what it needs as it is in the whole`() {
        val photo = shared.scene.photo(times = 8)
        val whole = photo.refined(MOST)
        // The second is so large that several cores draw it.
        for (part in listOf(Part(301, 207, 340, 280), Part(37, 5, 905, 653), photo.whole)) {
            assertArrayEquals("$part", whole.cut(part).pixels, photo.refined(MOST, part = part).pixels)
        }
        checkNotNull(Refining.of(MOST, photo.width, photo.height, 1.0)).use {
            val (left, top, right, bottom) = it.needs(Part(301, 207, 340, 280))
            assertTrue(left in 1 until 301 && top in 1 until 207)
            assertTrue(right in 341 until photo.width && bottom in 281 until photo.height)
            assertEquals("no more than there is", photo.whole, it.needs(Part(3, 4, photo.width - 1, photo.height)))
        }
    }

    @Test
    fun `is there only when there is something to do`() {
        for (nothing in listOf("{}", """{"exposure": 1, "sharpness": {"radius": 3}}""", "no JSON")) {
            assertNull(Refining.of(nothing, 100, 100, 1.0))
        }
        assertNull("a thumbnail shows no noise", Refining.of("""{"noise": 5}""", 100, 100, 0.001))
    }

    @Test
    fun `refuses pixels and parts that are not of the picture`() {
        val refining = checkNotNull(Refining.of(MOST, 100, 100, 1.0))
        val part = Part(0, 0, 50, 50)
        val enough = refining.needs(part).run { width * height * BYTES }
        assertEquals(50 * 50 * BYTES, refining.draw(part, ByteArray(enough + 1)).size)
        assertThrows(RuntimeException::class.java) { refining.draw(part, ByteArray(enough - 1)) }
        for (wrong in listOf(Part(0, 0, 101, 10), Part(5, 5, 5, 10), Part(-1, 0, 5, 5))) {
            assertThrows(RuntimeException::class.java) { refining.needs(wrong) }
        }
        refining.close()
        assertThrows(RuntimeException::class.java) { refining.needs(part) }
    }
}
