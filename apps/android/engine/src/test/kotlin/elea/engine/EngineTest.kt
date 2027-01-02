package elea.engine

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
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
        detail: DetailMap? = null,
    ) = checkNotNull(Development.of(adjustments, space, light, detail))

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
    fun `the maps that settings need are known`() {
        for ((settings, light, detail) in listOf(
            Triple("""{"exposure": 0.5, "vignette": {"amount": 10}}""", false, false),
            Triple("""{"evenLight": 80}""", true, false),
            Triple("""{"texture": -5}""", false, true),
            Triple("""{"clarity": 5, "evenLight": 80}""", true, true),
            Triple("""{"dehaze": 5}""", false, true),
            Triple("""{"evenLight": "much", "clarity": 5}""", false, false),
        )) {
            assertEquals(settings, light, Development.needsLight(settings))
            assertEquals(settings, detail, Development.needsDetail(settings))
        }
    }

    private val large = Rows(0, 30, width = 40, height = 30)
    private val parts = (0 until 30 step 8).map { Rows(it, minOf(8, 30 - it), 40, 30) }

    private fun pixelsOf(rows: Rows) =
        ByteArray(rows.count * ROW) {
            val at = rows.first * ROW + it
            if (at % 4 == 3) -1 else (at * 31 % 97 + at / 640).toByte()
        }

    /** What [draw] makes of the whole photo, once it is seen to do the same with parts of it. */
    private fun drawn(draw: (ByteArray, Rows) -> Unit): ByteArray {
        val whole = pixelsOf(large).also { draw(it, large) }
        val joined = parts.flatMap { rows -> pixelsOf(rows).also { draw(it, rows) }.asList() }
        assertArrayEquals(whole, joined.toByteArray())
        return whole
    }

    @Test
    fun `a photo is the same whole and in parts, also with even light and detail`() {
        val (light, detail) = LightMap(40, 30, Space.SRGB) to DetailMap(40, 30, Space.SRGB)
        // The array is longer than its last rows.
        val part = ByteArray(8 * ROW)
        for (rows in parts) {
            pixelsOf(rows).copyInto(part)
            listOf(light, detail).forEach { it.add(part, rows) }
        }
        for (settings in listOf(
            """{"evenLight": 80, "exposure": 0.5}""",
            """{"clarity": 60, "texture": 50, "exposure": 0.5}""",
            """{"dehaze": 70, "evenLight": 40}""",
        )) {
            val whole = development(settings, light = light, detail = detail).use { drawn(it::draw) }
            val without = development(settings).use { drawn(it::draw) }
            assertFalse(settings, whole.contentEquals(without))

            fun cut(pixels: ByteArray) =
                (9 until 21).flatMap { pixels.slice(it * ROW + 5 * 4 until it * ROW + 31 * 4) }.toByteArray()
            val inside = cut(pixelsOf(large))
            development(settings, light = light, detail = detail).use { it.draw(inside, Part(5, 9, 31, 21), 40, 30) }
            assertArrayEquals(settings, cut(whole), inside)
        }
        // One that is not needed changes nothing.
        val plain = """{"exposure": 0.5}"""
        assertArrayEquals(
            development(plain).use { drawn(it::draw) },
            development(plain, light = light, detail = detail).use { drawn(it::draw) },
        )
        light.close()
        detail.close()
    }

    @Test
    fun `a vignette is drawn on a picture of its size, and is what is laid over it`() {
        assertNull(Vignette.of("""{"clarity": 5, "vignette": {"midpoint": 5}}""", 40, 30))
        assertNull(Vignette.of("much", 40, 30))
        assertThrows(RuntimeException::class.java) { Vignette.of("{}", 40, 0) }
        val vignette = checkNotNull(Vignette.of("""{"vignette": {"amount": -80}}""", 40, 30))
        val (before, after) = pixelsOf(large) to drawn(vignette::draw)
        val veil = vignette.veil().map { it.toInt() and 0xff }
        assertEquals(40 * 30, veil.size)
        assertEquals("the middle", 0, veil[15 * 40 + 20])
        assertTrue("the corner", veil[0] > 100)
        for ((index, part) in veil.withIndex()) {
            val (old, new) = listOf(before, after).map { it[index * 4].toInt() and 0xff }
            assertEquals(old * (255 - part) / 255f, new.toFloat(), 1f)
            assertEquals(before[index * 4 + 3], after[index * 4 + 3])
        }
        assertThrows(RuntimeException::class.java) { vignette.draw(pixelsOf(large), Rows(0, 20, 60, 20)) }
        vignette.close()
        assertThrows(RuntimeException::class.java) { vignette.veil() }
    }

    @Test
    fun `grain is drawn on a picture of its size as strong as asked, and its pattern says how far`() {
        assertNull(Grain.of("""{"clarity": 5, "grain": {"size": 5}}""", 40, 30))
        assertNull(Grain.of("much", 40, 30))
        assertThrows(RuntimeException::class.java) { Grain.of("{}", 40, 0) }
        val grain = checkNotNull(Grain.of("""{"grain": {"amount": 40, "size": 80}}""", 40, 30))
        val (before, after) = pixelsOf(large) to drawn(grain::draw)
        assertArrayEquals(after, drawn { pixels, rows -> grain.draw(pixels, rows, amount = 40.0) })
        val texels = grain.texels()
        assertEquals(40 to 30, texels.width to texels.height)

        fun ByteArray.channel(at: Int) = this[at].toInt() and 0xff
        for (index in 0 until 40 * 30) {
            val number = texels.bytes.channel(index * 4) * 256 + texels.bytes.channel(index * 4 + 1) - 32768
            val old = List(3) { before.channel(index * 4 + it) }
            val light = (old[0] * 0.2126 + old[1] * 0.7152 + old[2] * 0.0722) / 255
            for ((channel, value) in old.withIndex()) {
                val room = minOf(value, 255 - value).toDouble()
                val step = (number / 256.0 * 0.4 * 4 * light * (1 - light)).coerceIn(-room, room)
                assertEquals(value + step, after.channel(index * 4 + channel).toDouble(), 0.51)
            }
            assertEquals(before[index * 4 + 3], after[index * 4 + 3])
        }
        assertThrows(RuntimeException::class.java) { grain.draw(pixelsOf(large), Rows(0, 20, 60, 20)) }
        grain.close()
        assertThrows(RuntimeException::class.java) { grain.texels() }
    }

    @Test
    fun `grain is that of the server`() {
        val cases = Json.parseToJsonElement(File("../../../crates/color/grain-cases.json").readText()).jsonArray
        assertFalse(cases.isEmpty())
        for (case in cases.map { it.jsonObject }) {
            val (width, height) = listOf("width", "height").map { case.getValue(it).jsonPrimitive.int }
            val colour = case.getValue("color").numbers().map(Int::toByte) + -1
            val pixels = ByteArray(width * height * 4) { colour[it % 4] }
            val grain = checkNotNull(Grain.of("""{"grain":${case["grain"]}}""", width, height))
            grain.use { it.draw(pixels, Rows(0, height, width, height)) }
            for ((place, expected) in case.getValue("pixels").jsonArray.map {
                it.jsonArray.map { part -> part.numbers() }
            }) {
                val at = (place[1] * width + place[0]) * 4
                val drawn = pixels.slice(at until at + 3).map { it.toInt() and 0xff }
                // The pattern is rounded to 256th parts.
                for ((one, other) in drawn.zip(expected)) {
                    assertEquals("${case["grain"]} $place", other.toDouble(), one.toDouble(), 1.0)
                }
            }
        }
    }

    private fun JsonElement.numbers() = jsonArray.map { it.jsonPrimitive.int }

    /** The first three halves of each texel, which are small whole numbers and fractions here. */
    private fun Texture.colours(): List<List<Float>> {
        val halves = ByteBuffer.wrap(texels).order(ByteOrder.nativeOrder()).asShortBuffer()
        return List(width * height) { texel -> List(3) { java.lang.Float.float16ToFloat(halves[texel * 4 + it]) } }
    }

    @Test
    fun `a table is a texture of whole rows, with the places along a side before the colours`() {
        for (fineness in Fineness.entries) {
            val development = Development.of("{}", Space.SRGB, light = null, detail = null, fineness = fineness)
            val texture = checkNotNull(development).use { it.texture() }
            val colours = texture.colours()
            val size = fineness.size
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
                for ((actual, expected) in table[index].zip(colour)) {
                    assertEquals("$fineness $index", expected, actual, 0.002f)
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
    fun `the detail of a photo is a map of its areas, a finer one and its haze`() {
        val detail = DetailMap(1024, 512, Space.SRGB)
        val row = ByteArray(1024 * 4) { if (it % 4 == 3) -1 else 100 }
        repeat(512) { detail.add(row, Rows(it, 1, 1024, 512)) }
        val (areas, fine) = detail.areas() to detail.fine()
        assertEquals(512 to 256, areas.width to areas.height)
        assertEquals(1024 to 512, fine.width to fine.height)
        assertEquals("nothing differs from what is around it", 128, fine.bytes[0].toInt() and 0xff)
        assertEquals(listOf<Byte>(0, -1), fine.bytes.slice(2..3))
        val (red, green, blue, lost) = detail.haze().asList()
        assertEquals("grey", red, blue, 0.001f)
        assertEquals("grey", red, green, 0.001f)
        assertTrue("$lost", lost >= 0)
        assertThrows(RuntimeException::class.java) { detail.add(row, Rows(0, 1, 1024, 512)) }
        detail.close()
        assertThrows(RuntimeException::class.java) { detail.areas() }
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
            assertNull(unknown, Development.of(unknown, Space.SRGB, light = null, detail = null))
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

    private companion object {
        /** Bytes of a row of the large photo. */
        const val ROW = 40 * 4
    }
}
