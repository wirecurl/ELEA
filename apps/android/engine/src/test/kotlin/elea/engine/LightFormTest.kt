package elea.engine

import elea.core.LightForm
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LightFormTest {
    private val odd = FORMAT.parseToJsonElement("""{"low": 5}""")

    private val whole =
        FORMAT
            .parseToJsonElement(
                """
                {"process": 2, "look": {"name": "dusk", "lut": "${"0a".repeat(32)}", "strength": 50.0},
                 "curves": {${listOf("master", "red", "green", "blue").joinToString { "\"$it\": $LINE" }}}}
                """,
            ).jsonObject
            .let { rest ->
                val all =
                    Setting.entries +
                        ColourRange.entries.flatMap { of ->
                            ColourPart.entries.map { RangePart(of, it) }
                        } +
                        Tone.entries.flatMap { of -> ColourPart.entries.map { TonePart(of, it) } }
                val amounts = all.fold(Colour.PLAIN) { colour, setting -> colour.with(setting, 2.0) }
                JsonObject(FORMAT.parseToJsonElement(amounts.adjustments).jsonObject + rest)
            }

    /** The same with something odd in the place of each of its values in turn, by where that is. */
    private fun JsonElement.spoilt(at: String = ""): Map<String, JsonElement> =
        when (this) {
            is JsonObject -> {
                entries
                    .flatMap { (name, value) ->
                        value.spoilt("$at/$name").map { (at, other) -> at to JsonObject(this + (name to other)) }
                    }.toMap()
            }

            is JsonArray -> {
                first().spoilt("$at/0").mapValues { (_, other) -> JsonArray(listOf(other) + drop(1)) }
            }

            else -> {
                mapOf(at to odd)
            }
        }

    /** Whether the engine reads it, which has everything neutral otherwise. */
    private fun isRead(adjustments: JsonElement): Boolean {
        val marked = JsonObject(mapOf("contrast" to FORMAT.parseToJsonElement("7.0")) + adjustments.jsonObject)
        return Colour.of("""{"adjustments": $marked}""")[Setting.CONTRAST] != 0.0
    }

    @Test
    fun `what the engine cannot read is known for that, whichever setting it is`() {
        assertTrue(LightForm.isReadable(whole, null) && isRead(whole))
        val spoilt = whole.spoilt()
        assertEquals("24 settings, 24 parts of ranges, 12 of tones, process, look and curves", 76, spoilt.size)
        for ((at, adjustments) in spoilt) {
            assertFalse(at, isRead(adjustments))
            assertFalse(at, LightForm.isReadable(adjustments, null))
        }
    }

    @Test
    fun `nothing is taken for readable that the engine cannot read`() {
        val values =
            listOf("null", "5", "5.0", "\"5\"", "true", "-3", "256", "{}", "[]", "[5]", """{"haze":{"to":1}}""")
        val points =
            listOf("""[{"x":0,"y":0}]""", """[{"x":0,"y":0,"soft":1}]""", """[{"x":0}]""").map { """{"red":$it}""" }
        val looks = listOf("", ""","lut":null""", ""","lut":5""").map { """{"name":"dusk","strength":5$it}""" }
        for (name in whole.keys) {
            for (value in values + points + looks + """{"name":"dusk"}""" + """{"strength":5}""") {
                val adjustments = FORMAT.parseToJsonElement("""{"$name": $value}""")
                assertTrue("$adjustments", isRead(adjustments) || !LightForm.isReadable(adjustments, null))
            }
        }
        for (text in listOf(
            """{"haze":{"to":1}}""",
            """{"curves":${points[0]}}""",
            """{"look":${looks[1]}}""",
            """{"process":null}""",
        )) {
            assertTrue(text, LightForm.isReadable(FORMAT.parseToJsonElement(text), null))
        }
    }

    @Test
    fun `a style is read as a whole or not at all`() {
        val styles =
            listOf(
                """{"strength":50}""" to true,
                """{"strength":50,"name":null,"exact":true,"grain":{"size":2},"own":{"haze":{}}}""" to true,
                """{"strength":50,"name":"Mine","adjustments":{},"fitted":{"contrast":4.5}}""" to true,
                "{}" to false,
                """{"strength":"half"}""" to false,
                """{"strength":50,"name":5}""" to false,
                """{"strength":50,"exact":1}""" to false,
                """{"strength":50,"own":{"contrast":{}}}""" to false,
                """{"strength":50,"fitted":null}""" to false,
            )
        for ((text, isReadable) in styles) {
            assertEquals(text, isReadable, LightForm.isReadable(null, FORMAT.parseToJsonElement(text)))
            assertEquals(text, isReadable, Colour.of("""{"adjustments":{"tint":1.0},"style":$text}""").style != null)
        }
        assertTrue(LightForm.isReadable(null, null))
    }

    private companion object {
        const val LINE = """[{"x": 0.0, "y": 0.0}, {"x": 255.0, "y": 200.0}]"""
    }
}
