package elea.core

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.encodeToJsonElement
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val PERSON = ""","kind":"person""""

class MaskTest {
    private val gradient = """{"gradient":{"from":[0.5,0.1],"to":[0.5,0.4]}"""

    private val map = "0a".repeat(32)
    private val sky = "0b".repeat(32)

    private fun known(vararg masks: String) =
        Mask.allKnown(Json.parseToJsonElement(masks.joinToString(",", prefix = "[", postfix = "]")))

    @Test
    fun `masks are read and written as the server has them`() {
        val masks =
            listOf(
                """{"gradient":{"from":[0.5,0.1],"to":[0.5,0.4]},"inverted":true,"adjustments":{"exposure":-1.0}}""",
                """{"circle":{"centre":[0.5,0.3],"radii":[0.2,0.1],"angle":30.0,"feather":50.0}}""",
                """{"strokes":[{"radius":0.1,"softness":50.0,"erases":true,"points":[[0.1,0.2],[0.3,0.4]]}],""" +
                    """"brightness":{"low":20.0,"high":100.0},"color":{"red":0.1,"yellow":-0.05,"tolerance":30.0}}""",
                """{"subject":{"map":"$map"}}""",
                """{"subject":{"map":"$map"},"strokes":[{"radius":0.1,"softness":50.0,"points":[[0.1,0.2]]}],""" +
                    """"inverted":true,"parts":[{"subtracts":true,"subject":{"map":"$map"}}]}""",
                """{"subject":{"map":"$sky","kind":"sky"}}""",
                """{"subject":{"map":"$sky","kind":"sky"},"inverted":true}""",
            )
        val ofPersons =
            listOf(
                """{"subject":{"map":"$map","kind":"person"}}""",
                """{"subject":{"map":"$map","kind":"person"},"inverted":true}""",
                """{"subject":{"map":"$map","kind":"everyone"}}""",
                """{"subject":{"map":"$map","kind":"everyone"},"inverted":true}""",
            )
        // All of them would be more than a photo can have.
        val read = listOf(masks, ofPersons).flatMap { checkNotNull(known(*it.toTypedArray())) }
        val combined =
            """$gradient,"parts":[{"subtracts":true,"inverted":true,"circle":""" +
                """{"centre":[0.5,0.3],"radii":[0.2,0.1],"feather":50.0}},""" +
                """{"strokes":[{"radius":0.1,"softness":50.0,"points":[[0.1,0.2]]}]}],""" +
                """"brightness":{"low":20.0,"high":60.0,"inverted":true},""" +
                """"color":{"red":0.1,"yellow":-0.05,"tolerance":30.0,"inverted":true}}"""
        assertEquals(
            Json.parseToJsonElement(combined),
            Json.encodeToJsonElement(checkNotNull(known(combined)).single()),
        )
        assertEquals(MaskKind.entries, read.map { it.kind })
        assertEquals(listOf(false) + List(10) { true }, read.map { it.isNeutral })
        assertEquals(
            Place(0.1, 0.2),
            read[2]
                .strokes
                .single()
                .points
                .first(),
        )
        assertEquals((masks + ofPersons).map(Json::parseToJsonElement), read.map { Json.encodeToJsonElement(it) })
    }

    @Test
    fun `what a later app says of masks makes them unknown`() {
        assertEquals(1, known("$gradient}")?.size)
        assertNull("a field", known("""$gradient,"glow":true}"""))
        assertNull("of a subject", known("""{"subject":{"map":"$map","sharp":true}}"""))
        assertNull("an amount", known("""$gradient,"adjustments":{"grain":10.0}}"""))
        assertNull("in a part of one", known("""{"circle":{"centre":[0,0],"radii":[1,1],"feather":1,"corners":2}}"""))
        assertNull("of a colour", known("""$gradient,"color":{"red":0,"yellow":0,"tolerance":1,"hue":1}}"""))
        assertNull("of a part", known("""$gradient,"parts":[{"circle":null,"grows":true}]}"""))
        assertNull("no place in a photo", known("""{"gradient":{"from":[0.5,0.1,0.2],"to":[0.5,0.4]}}"""))
        assertNull("something else", known("\"sky\""))
        assertNull(Mask.allKnown(Json.parseToJsonElement("{}")))
        assertNull("more than there can be", known(*Array(MOST_MASKS + 1) { "$gradient}" }))
        assertEquals(MOST_MASKS, known(*Array(MOST_MASKS) { "$gradient}" })?.size)

        fun parts(count: Int) = """$gradient,"parts":[${Array(count) { "$gradient}" }.joinToString(",")}]}"""
        assertEquals(1, known(parts(MOST_PARTS))?.size)
        assertNull("more parts than there can be", known(parts(MOST_PARTS + 1)))
        assertEquals(3, known(*Array(3) { parts(MOST_PARTS) })?.size)
        assertNull("more shapes than there can be", known(*Array(3) { parts(MOST_PARTS) }, "$gradient}"))
    }

    @Test
    fun `masks of a photo are of two subjects at most, and each of one`() {
        fun of(
            map: String,
            more: String = "",
        ) = """{"subject":{"map":"$map"$more}}"""
        val ofSky = of(sky, ""","kind":"sky"""")
        assertEquals(
            listOf(Subject(map), Subject(sky, SubjectKind.SKY)),
            known("$gradient}", of(map), """$gradient,"parts":[$ofSky,$ofSky]}""", of(map))?.subjects,
        )
        assertEquals(emptyList<Subject>(), known("$gradient}")?.subjects)
        assertEquals("of the same kind", 2, known(of(map), of(sky))?.subjects?.size)
        assertEquals(
            "two persons",
            2,
            listOf(map, sky).map { of(it, PERSON) }.let { (a, b) -> known(a, b)?.subjects?.size },
        )
        assertNull("of three", known(of(map), ofSky, of("0c".repeat(32))))
        assertNull("one of two persons", known("""{"subject":{"map":"$map"$PERSON},"parts":[${of(sky, PERSON)}]}"""))
        assertNull("one of two", known("""{"subject":{"map":"$map"},"parts":[$ofSky]}"""))
        assertNull("in its parts", known("""$gradient,"parts":[${of(map)},$ofSky]}"""))
    }

    @Test
    fun `only the kinds of others than the subject are written, and one of a later version is unknown`() {
        assertEquals("""{"map":"$map"}""", Json.encodeToString(Subject(map)))
        assertEquals("""{"map":"$map","kind":"sky"}""", Json.encodeToString(Subject(map, SubjectKind.SKY)))
        assertEquals("""{"map":"$map","kind":"person"}""", Json.encodeToString(Subject(map, SubjectKind.PERSON)))
        assertNull(known("""{"subject":{"map":"$map","kind":"moon"}}"""))
        assertNull("in a part", known("""$gradient,"parts":[{"subject":{"map":"$map","kind":"moon"}}]}"""))
    }

    @Test
    fun `the opposite of a mask takes away what was added and the other way round`() {
        val gradient = Gradient(Place(0.5, 0.1), Place(0.5, 0.4))
        val within = MaskPart(subtracts = true, inverted = true, gradient = gradient)
        val mask = Mask(gradient, parts = listOf(within, MaskPart(gradient = gradient)))
        val opposite = mask.opposite()
        assertTrue(opposite.inverted)
        assertEquals(listOf(false to true, true to false), opposite.parts.map { it.subtracts to it.inverted })
        assertEquals(mask, opposite.opposite())
    }

    @Test
    fun `a mask is neutral while it changes nothing`() {
        val mask = Mask(Gradient(Place(0.5, 0.1), Place(0.5, 0.4)))
        assertTrue(mask.isNeutral)
        assertTrue(mask.copy(adjustments = mapOf("exposure" to 0.0)).isNeutral)
        assertFalse(mask.copy(adjustments = mapOf("exposure" to 0.5)).isNeutral)
    }
}
