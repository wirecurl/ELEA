package elea.engine

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Exported only for this test, by a build of `crates/android` for tests. */
internal object Panics {
    @JvmStatic
    external fun panic()
}

class EngineTest {
    private val photo = pixels(200, 60, 40, 255, 20, 90, 160, 255)
    private val both = Rows(first = 0, count = 1, width = 2, height = 1)

    private fun pixels(vararg channels: Int) = ByteArray(channels.size) { channels[it].toByte() }

    private fun development(
        adjustments: String,
        space: Space = Space.SRGB,
        light: LightMap? = null,
    ) = checkNotNull(Development.of(adjustments, space, light))

    private fun developed(
        adjustments: String,
        space: Space = Space.SRGB,
    ) = photo.copyOf().also { pixels -> development(adjustments, space).use { it.draw(pixels, both) } }

    @Test
    fun `light and colour change in place`() {
        assertArrayEquals(photo, developed("{}"))
        val grey = developed("""{"saturation": -100}""").map { it.toInt() and 0xff }
        for (pixel in grey.chunked(4)) {
            assertEquals("$grey", 1, pixel.take(3).distinct().size)
            assertEquals(255, pixel[3])
        }
    }

    @Test
    fun `a photo is the same whole and in parts, also with even light`() {
        val (width, height) = 40 to 30
        val large = ByteArray(width * height * 4) { if (it % 4 == 3) -1 else (it * 31 % 97 + it / 640).toByte() }
        val row = width * 4
        val settings = """{"evenLight": 80, "exposure": 0.5}"""
        assertTrue(Development.evensLight(settings))
        assertFalse(Development.evensLight("""{"exposure": 0.5}"""))
        assertFalse(Development.evensLight("""{"evenLight": "much"}"""))
        LightMap(width, height, Space.SRGB).use { light ->
            // The array is longer than its last rows.
            val part = ByteArray(8 * row)
            val parts = (0 until height step 8).map { Rows(it, minOf(8, height - it), width, height) }
            for (rows in parts) {
                large.copyInto(part, 0, rows.first * row, (rows.first + rows.count) * row)
                light.add(part, rows)
            }
            development(settings, light = light).use { development ->
                val whole = large.copyOf().also { development.draw(it, Rows(0, height, width, height)) }
                val joined =
                    parts.flatMap { rows ->
                        val from = rows.first * row
                        val drawn = large.copyOfRange(from, from + rows.count * row)
                        drawn.also { development.draw(it, rows) }.asList()
                    }
                assertArrayEquals(whole, joined.toByteArray())
                development(settings).use {
                    val uneven = large.copyOf()
                    it.draw(uneven, Rows(0, height, width, height))
                    assertFalse(whole.contentEquals(uneven))
                }
            }
        }
    }

    /** The first three halves of each texel, which are small whole numbers and fractions here. */
    private fun Texture.colours(): List<List<Float>> {
        val halves = ByteBuffer.wrap(texels).order(ByteOrder.nativeOrder()).asShortBuffer()
        return List(width * height) { texel -> List(3) { java.lang.Float.float16ToFloat(halves[texel * 4 + it]) } }
    }

    @Test
    fun `a table is a texture of whole rows, with the places along a side before the colours`() {
        for (detail in Detail.entries) {
            val texture = checkNotNull(Development.of("{}", Space.SRGB, null, detail = detail)).use { it.texture() }
            val colours = texture.colours()
            val size = detail.size
            assertEquals(256, texture.width)
            assertEquals((257 + size * size * size + 255) / 256, texture.height)
            assertEquals(listOf(0f, 0f, 0f), colours[0])
            assertEquals(listOf(1f, 1f, 1f), colours[256])
            val table = colours.drop(257)
            for ((index, colour) in listOf(
                0 to listOf(0f, 0f, 0f),
                size - 1 to listOf(1f, 0f, 0f),
                size * (size - 1) to listOf(0f, 1f, 0f),
                size * size * (size - 1) to listOf(0f, 0f, 1f),
            )) {
                table[index].zip(colour) { actual, expected ->
                    assertEquals("$detail $index", expected, actual, 0.002f)
                }
            }
        }
    }

    @Test
    fun `the map of a photo is a texture of its shape`() {
        LightMap(512, 256, Space.SRGB).use { light ->
            val row = ByteArray(512 * 4) { -1 }
            repeat(256) { light.add(row, Rows(it, 1, 512, 256)) }
            val texture = light.texture()
            assertEquals(256 to 128, texture.width to texture.height)
            val (slope, offset) = texture.colours().first()
            assertEquals("white is as bright as white", 2.47f, slope * 2.47f + offset, 0.01f)
        }
        LightMap(2, 1, Space.SRGB).also { it.close() }.let {
            assertThrows(RuntimeException::class.java) { it.texture() }
        }
    }

    @Test
    fun `the numbers of a picture mean what its space says`() {
        val warm = """{"temperature": 40}"""
        assertFalse(developed(warm).contentEquals(developed(warm, Space.DISPLAY_P3)))
        assertArrayEquals(photo, developed("{}", Space.DISPLAY_P3))
    }

    @Test
    fun `what a later version wrote is ignored, but a look or a form of it cannot be drawn`() {
        assertArrayEquals(developed("""{"contrast": 20}"""), developed("""{"contrast": 20, "haze": {"amount": 5}}"""))
        val table = "a".repeat(64)
        for (unknown in listOf(
            """{"exposure": 1, "look": {"name": "later", "strength": 100}}""",
            """{"exposure": 1, "look": {"name": "Film", "lut": "$table", "strength": 100}}""",
            """{"exposure": "bright"}""",
        )) {
            assertNull(unknown, Development.of(unknown, Space.SRGB, light = null))
        }
    }

    @Test
    fun `rows that are not in the photo or the array are refused`() {
        development("""{"exposure": 1}""").use { development ->
            for (rows in listOf(
                Rows(0, 1, 3, 1),
                Rows(0, 1, -1, 1),
                Rows(0, 2, 1, 1),
                Rows(-1, 1, 2, 1),
                Rows(1, 0, 2, 1),
                Rows(Int.MAX_VALUE, 1, 2, 1),
                Rows(0, Int.MAX_VALUE, Int.MAX_VALUE, Int.MAX_VALUE),
            )) {
                val pixels = photo.copyOf()
                assertThrows("$rows", RuntimeException::class.java) { development.draw(pixels, rows) }
                assertArrayEquals(photo, pixels)
            }
        }
        assertThrows(RuntimeException::class.java) { LightMap(0, 10, Space.SRGB) }
    }

    @Test
    fun `what was closed is gone, and a map that is in use takes no more`() {
        val light = LightMap(2, 1, Space.SRGB)
        light.add(photo, both)
        val development = development("""{"evenLight": 50}""", light = light)
        light.close()
        development.draw(photo.copyOf(), both)
        assertThrows(RuntimeException::class.java) { light.add(photo, both) }
        assertThrows(RuntimeException::class.java) { development("{}", light = light) }
        development.close()
        development.close()
        assertThrows(RuntimeException::class.java) { development.draw(photo.copyOf(), both) }
        LightMap(2, 1, Space.SRGB).use {
            it.add(photo, both)
            development("""{"evenLight": 50}""", light = it).use { again -> again.draw(photo.copyOf(), both) }
            assertThrows(RuntimeException::class.java) { it.add(photo, both) }
        }
    }

    @Test
    fun `a panic arrives as an exception and the app goes on`() {
        assertNotNull(developed("{}"))
        val panic = assertThrows(RuntimeException::class.java) { Panics.panic() }
        assertTrue(panic.message.orEmpty(), panic.message.orEmpty().contains("on purpose"))
        assertArrayEquals(photo, developed("{}"))
    }
}
