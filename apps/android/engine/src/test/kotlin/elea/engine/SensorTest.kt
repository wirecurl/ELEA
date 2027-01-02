package elea.engine

import elea.core.Circle
import elea.core.Mask
import elea.core.Place
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.double
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File
import kotlin.math.abs

/** With the cases that the server, the web app and this one agree on. */
class SensorTest {
    private val lenient = Json { ignoreUnknownKeys = true }

    /** An edit, whether it asks for light, and what does the same from the picture. */
    @Serializable
    private class BaseCase(
        val edit: JsonObject,
        val style: JsonElement,
        val asks: Boolean,
        val carried: JsonObject,
        @SerialName("carried_style") val carriedStyle: JsonElement,
    )

    @Serializable
    private class Scene(
        val field: Int,
        val width: Int,
        val height: Int,
        val areas: List<Area>,
    ) {
        @Serializable
        class Area(
            val left: Int,
            val top: Int,
            val width: Int,
            val height: Int,
            val colors: List<List<Int>>,
        )

        val rows get() = Rows(0, height, width, height)

        fun pixels() =
            ByteArray(width * height * 4) {
                val (x, y) = it / 4 % width to it / 4 / width
                val area =
                    areas.last { area -> x - area.left in 0 until area.width && y - area.top in 0 until area.height }
                (area.colors[(x / field + y / field) % 2] + 255)[it % 4].toByte()
            }
    }

    @Serializable
    private class LightCase(
        val adjustments: JsonObject,
        val masks: List<Mask>,
        val pixels: List<List<List<Int>>>,
    )

    @Serializable
    private class LightCases(
        val rendering: JsonObject,
        val picture: Scene,
        val sensor: Scene,
        val cases: List<LightCase>,
    )

    private fun read(name: String) = File("../../../crates/color/$name.json").readText()

    private val light = lenient.decodeFromString<LightCases>(read("raw-cases"))
    private val pixels = light.picture.pixels()
    private val codes = light.sensor.pixels()
    private val rows = light.picture.rows

    private fun colour(
        edit: JsonObject,
        style: JsonElement,
    ) = Colour.of(
        buildJsonObject {
            put("adjustments", edit.getValue("adjustments"))
            if (style != JsonNull) put("style", style)
            edit["raw"]?.let { put("raw", it) }
        }.toString(),
    )

    private fun masks(edit: JsonObject) = edit["masks"]?.let { lenient.decodeFromJsonElement<List<Mask>>(it) }.orEmpty()

    private fun assertNear(
        expected: Double?,
        actual: Double?,
        about: String,
    ) = assertEquals(about, expected ?: 0.0, actual ?: 0.0, 1e-6)

    private fun JsonElement.temperature() = jsonObject["temperature"]?.let { it as JsonPrimitive }?.double

    @Test
    fun `an edit is carried from one start to the other as on the server`() {
        val cases = lenient.decodeFromString<List<BaseCase>>(read("base-cases"))
        assertTrue(cases.size > 5)
        for (case in cases) {
            val about = "${case.edit}"
            val (colour, masks) = colour(case.edit, case.style) to masks(case.edit)
            val (from, to) = Base.entries.run { if ("raw" in case.edit) last() to first() else first() to last() }
            assertEquals(about, from, colour.base)
            assertEquals(about, case.asks, colour.asksForLight(masks))
            val carried = colour.carried(to, masks)
            assertEquals(about, to, carried.colour.base)
            assertNear(case.carried.getValue("adjustments").temperature(), carried.colour[Setting.TEMPERATURE], about)
            for ((expected, mask) in masks(case.carried).zip(carried.masks)) {
                assertNear(expected.adjustments["temperature"], mask.adjustments["temperature"], about)
                assertEquals(about, expected.adjustments - "temperature", mask.adjustments - "temperature")
            }
            val style = Json.parseToJsonElement(carried.colour.text).jsonObject["style"]
            if (case.carriedStyle == JsonNull) {
                assertNull(about, style)
            } else {
                for (end in listOf("own", "fitted")) {
                    val (expected, found) = listOf(case.carriedStyle, checkNotNull(style)).map { it.jsonObject[end] }
                    assertNear(expected?.temperature(), found?.temperature(), "$about $end")
                }
            }
        }
    }

    @Test
    fun `masks keep where they are when what they add is carried`() {
        val masks = listOf(round.copy(adjustments = mapOf("temperature" to 60.0)), round)
        val lit = Colour.PLAIN.with(Setting.TEMPERATURE, 40.0).startingFrom(Base.LIGHT)
        val (colour, carried) = lit.carried(Base.PICTURE, masks)
        assertTrue("$carried", carried.first().adjustments.getValue("temperature") < 60)
        assertEquals(
            "no picture has more than 100",
            100.0,
            colour[Setting.TEMPERATURE] + carried.first().warmth(),
            1e-6,
        )
        assertEquals(masks, carried.map { it.copy(adjustments = masks[carried.indexOf(it)].adjustments) })
    }

    private fun Mask.warmth() = adjustments.getValue("temperature")

    private fun development(
        case: LightCase,
        places: MaskPlaces,
        sensor: Sensor?,
        base: Base = Base.LIGHT,
        fineness: Fineness = Fineness.FINE,
    ): Development {
        val drawn = case.masks.ifEmpty { null }?.let { PhotoMasks(it, places, brightness = null, tints = null) }
        val settings = "${case.adjustments}"
        val even = LightMap(rows.width, rows.height, Space.SRGB).also { it.add(pixels, rows) }
        val detail = DetailMap(rows.width, rows.height, Space.SRGB).also { it.add(pixels, rows) }
        val made =
            Development.of(settings, Space.SRGB, even, detail, null, fineness, drawn, base = base, sensor = sensor)
        return checkNotNull(made)
    }

    private fun <T> withSensor(use: (Sensor, MaskPlaces) -> T): T =
        checkNotNull(Sensor.of("${light.rendering}")).use { sensor ->
            MaskPlaces(rows.width, rows.height).use { use(sensor, it) }
        }

    @Test
    fun `a photo in other light is that of the server, whole and in parts`() =
        withSensor { sensor, places ->
            assertTrue(light.cases.size > 5)
            for (case in light.cases) {
                val about = "${case.adjustments}"
                development(case, places, sensor).use { development ->
                    assertTrue(development.isLit)
                    val whole = pixels.copyOf().also { development.draw(it, rows, codes) }
                    for ((place, colour) in case.pixels) {
                        val at = (place[1] * rows.width + place[0]) * 4
                        colour.forEachIndexed { channel, expected ->
                            val found = whole[at + channel].toInt() and 0xff
                            assertEquals("$about $place", expected.toDouble(), found.toDouble(), 1.0)
                        }
                    }
                    val joined =
                        (0 until rows.height step 50).flatMap { first ->
                            val strip = Rows(first, minOf(50, rows.height - first), rows.width, rows.height)
                            val (from, to) = listOf(first, first + strip.count).map { it * rows.width * 4 }
                            val part = pixels.copyOfRange(from, to)
                            development.draw(part, strip, codes.copyOfRange(from, to))
                            part.asList()
                        }
                    assertArrayEquals(about, whole, joined.toByteArray())
                    val part = Part(33, 60, 190, 130)
                    val inside = cut(pixels, part)
                    development.draw(inside, part, rows.width, rows.height, cut(codes, part))
                    assertArrayEquals(about, cut(whole, part), inside)
                }
            }
        }

    @Test
    fun `a finger that moves a slider sees nearly what it leaves`() =
        withSensor { sensor, places ->
            for (case in light.cases) {
                val (quick, fine) =
                    listOf(Fineness.QUICK, Fineness.FINE).map { fineness ->
                        development(case, places, sensor, fineness = fineness).use { development ->
                            pixels.copyOf().also { development.draw(it, rows, codes) }
                        }
                    }
                val off = quick.zip(fine) { a, b -> abs((a.toInt() and 0xff) - (b.toInt() and 0xff)) }.sorted()
                assertTrue("${case.adjustments}", off[off.size * 99 / 100] <= 8)
            }
        }

    private fun cut(
        pixels: ByteArray,
        part: Part,
    ) = (part.top until part.bottom)
        .flatMap { pixels.slice((it * rows.width + part.left) * 4 until (it * rows.width + part.right) * 4) }
        .toByteArray()

    @Test
    fun `each table has one for the light where that changes`() =
        withSensor { sensor, places ->
            val masks =
                listOf(
                    round.copy(adjustments = mapOf("contrast" to 20.0)),
                    round.copy(adjustments = mapOf("temperature" to 20.0)),
                )
            val brighter = LightCase(JsonObject(mapOf("exposure" to JsonPrimitive(1.0))), masks, emptyList())
            development(brighter, places, sensor, fineness = Fineness.LIVE).use {
                assertNull(it.relight(0))
                assertNull(it.relight(1))
                val (light, table) = checkNotNull(it.relight(2)) to it.texture(2)
                assertEquals(table.width to table.height, light.width to light.height)
                assertThrows(RuntimeException::class.java) { it.relight(3) }
                assertTrue("lit all the same", it.isLit)
            }
        }

    @Test
    fun `without the light an edit from it is drawn on the picture as close as that comes`() =
        withSensor { sensor, places ->
            for (case in light.cases) {
                val about = "${case.adjustments}"
                val colour = Colour.of("""{"adjustments":${case.adjustments},"raw":1}""")
                val (carried, masks) = colour.carried(Base.PICTURE, case.masks)
                val near = Json.parseToJsonElement(carried.adjustments).jsonObject
                val expected =
                    development(LightCase(near, masks, emptyList()), places, sensor, Base.PICTURE).use { development ->
                        assertFalse("a picture needs no light", development.isLit)
                        pixels.copyOf().also { development.draw(it, rows) }
                    }
                val found =
                    development(case, places, sensor = null).use { development ->
                        assertFalse(development.isLit)
                        assertNull(development.relight(0))
                        pixels.copyOf().also { development.draw(it, rows) }
                    }
                // Beyond 100 the picture cannot be told so, but it can be drawn.
                if (carried[Setting.TEMPERATURE] in -99.0..99.0 && masks.all { it.isWithin(carried) }) {
                    assertArrayEquals(about, expected, found)
                } else {
                    assertNotEquals(about, expected.asList(), found.asList())
                }
            }
        }

    private fun Mask.isWithin(photo: Colour) =
        (adjustments["temperature"] ?: 0.0) + photo[Setting.TEMPERATURE] in -99.0..99.0

    @Test
    fun `what is missing or cannot be read is said`() =
        withSensor { sensor, places ->
            for (rendering in listOf("", "{}", "[]", """{"camera": 1}""", "${JsonObject(light.rendering - "table")}")) {
                assertNull(rendering, Sensor.of(rendering))
            }
            development(light.cases.first(), places, sensor).use { development ->
                assertThrows(RuntimeException::class.java) { development.draw(pixels.copyOf(), rows) }
                assertThrows(RuntimeException::class.java) { development.draw(pixels.copyOf(), rows, ByteArray(8)) }
            }
            val closed = checkNotNull(Sensor.of("${light.rendering}")).also { it.close() }
            assertThrows(RuntimeException::class.java) { development(light.cases.first(), places, closed) }
            assertNotNull(sensor)
        }

    @Test
    fun `from the light starts only what asks for some`() {
        val warm = Colour.PLAIN.with(Setting.TEMPERATURE, 40.0)
        val before = warm.exposing(emptyList(), editing = 13)
        val lit = warm.startingFrom(Base.LIGHT)
        assertEquals("""{"adjustments":{"temperature":40.0},"raw":1}""", lit.text)
        assertEquals(lit, lit.settled(emptyList(), before))
        assertEquals(lit, lit.developing())
        assertEquals(lit, lit.withoutLook())
        assertEquals(Colour.PLAIN, lit.with(Setting.TEMPERATURE, 0.0).settled(emptyList(), before))
        val masks = listOf(round.copy(adjustments = mapOf("exposure" to -1.0)))
        assertEquals(
            Base.LIGHT,
            Colour.PLAIN
                .startingFrom(Base.LIGHT)
                .settled(masks, before)
                .base,
        )
        val brighter = listOf(round.copy(adjustments = mapOf("exposure" to 1.0)))
        assertEquals(
            Base.PICTURE,
            Colour.PLAIN
                .startingFrom(Base.LIGHT)
                .settled(brighter, before)
                .base,
        )
    }

    @Test
    fun `what is copied does the same to a photo that starts from something else`() {
        val lit = Colour.PLAIN.with(Setting.TEMPERATURE, 60.0).startingFrom(Base.LIGHT)
        val onPicture = lit.carried(Base.PICTURE).colour
        val warm = Colour.PLAIN.with(Setting.TEMPERATURE, 20.0)
        val asking = listOf(round.copy(adjustments = mapOf("tint" to 9.0)))
        assertTrue("$onPicture", onPicture[Setting.TEMPERATURE] > 70)
        assertEquals("from its light, too", lit, lit.copiedTo(warm, emptyList(), hasRaw = true))
        assertEquals("without any", onPicture, lit.copiedTo(Colour.PLAIN, emptyList(), hasRaw = false))
        assertEquals("its mask goes by the picture", onPicture, lit.copiedTo(Colour.PLAIN, asking, hasRaw = true))
        assertEquals("one from the picture stays that", onPicture, onPicture.copiedTo(warm, emptyList(), hasRaw = true))
        val back = onPicture.copiedTo(lit, emptyList(), hasRaw = true)
        assertEquals(Base.LIGHT, back.base)
        assertEquals(60.0, back[Setting.TEMPERATURE], 1e-6)
        val contrast = Colour.PLAIN.with(Setting.CONTRAST, 9.0)
        assertEquals("nothing asks for light any more", contrast, contrast.copiedTo(lit, emptyList(), hasRaw = true))
        assertEquals(Base.LIGHT, contrast.copiedTo(lit, asking, hasRaw = true).base)
    }

    private val round = Mask(circle = Circle(Place(0.5, 0.4), Place(0.2, 0.1), feather = 50.0))
}
