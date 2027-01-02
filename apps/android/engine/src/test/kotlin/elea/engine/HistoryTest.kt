package elea.engine

import elea.core.Place
import elea.core.RedEye
import elea.core.Retouch
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.int
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

private const val WHOLE = """{"left":0.0,"top":0.0,"width":1.0,"height":1.0}"""

class HistoryTest {
    private fun geometry(
        turns: Int = 0,
        mirrored: Boolean = false,
        straighten: Double = 0.0,
        crop: String = WHOLE,
    ) = """{"mirrored":$mirrored,"quarterTurns":$turns,"straighten":$straighten,"crop":$crop}"""

    private fun stage(
        geometry: String = geometry(),
        colour: Colour = Colour.PLAIN,
    ) = Stage(geometry, colour.text, isKnown = true)

    /** An edit as the server sends it. */
    private fun edit(
        adjustments: String = "{}",
        more: String = "",
    ) = """{"mirrored":false,"quarterTurns":0,"straighten":0.0,"crop":$WHOLE,"adjustments":$adjustments$more}"""

    @Test
    fun `two states are the same as the server compares them`() {
        val line = """{"curves":{"master":[{"x":0,"y":0},{"x":255,"y":255}]},"contrast":0.0}"""
        assertTrue(isSameState(edit(), edit(line, more = ""","masks":[],"perspective":{}""")))
        assertFalse(isSameState(edit(), edit("""{"curves":{"master":[{"x":30,"y":30},{"x":255,"y":255}]}}""")))
        assertFalse(isSameState(edit(), edit("""{"contrast":1}""")))
        val look = """{"look":{"name":"deep","strength":50}}"""
        val full = """{"look":{"name":"deep","strength":100}}"""
        val style = """{"adjustments":$full,"exact":true,"strength":50,"fitted":$full}"""
        assertTrue(isSameState(edit(look), edit(look, more = ""","style":$style""")))
        val named = style.dropLast(1) + ""","name":"Mine"}"""
        assertFalse(isSameState(edit(look), edit(look, more = ""","style":$named""")))
        assertThrows(RuntimeException::class.java) { isSameState(edit(), "{}") }
    }

    @Test
    fun `what only a later app knows is told from what this one changes`() {
        fun unknown(state: String) = unknownOf(state)?.let(Json::parseToJsonElement)
        val bright = """{"contrast":5,"sharpness":{"amount":3}}"""
        val none = ""","masks":[],"retouch":[],"eyes":[],"raw":0"""
        listOf(edit(), edit(bright), edit(more = none)).forEach { assertNull(it, unknown(it)) }
        val beside =
            listOf(
                ""","lens":null""",
                ""","masks":[{"fog":1}]""",
                ""","raw":9""",
                ""","style":{"strength":50,"grain":2}""",
            )
        for ((later, changed) in beside.map { edit(more = it) to edit(bright, more = it) } +
            listOf(
                edit("""{"haze":3}""") to edit("""{"haze":3,"contrast":5}"""),
                edit("""{"sharpness":{"mode":1}}""") to edit("""{"sharpness":{"mode":1,"amount":3}}"""),
            )) {
            assertNotNull(later, unknown(later))
            assertEquals(unknown(later), unknown(changed))
        }
        val odd = edit("""{"contrast":{"low":5}}""")
        assertEquals("all of what nobody reads", Json.parseToJsonElement(odd), unknown(odd))
        assertThrows(RuntimeException::class.java) { unknownOf("[]") }
    }

    private fun entry(
        id: Int,
        action: String,
        edit: String?,
        more: String = "",
    ) = """{"id":$id,"action":"$action","edit":$edit,"style":null,"createdAt":"2026-05-01T10:00:0$id.5Z"$more}"""

    private fun history(vararg entries: String) =
        History("""{"entries":[${entries.joinToString()}],"later":1}""", 4000, 3000)

    private fun phrases(vararg stages: Stage) = Stage.words(stages.toList(), 4000, 3000).map { it.phrases }

    @Test
    fun `each step says what it changed`() {
        val bright = Colour.PLAIN.with(Setting.EXPOSURE, 0.5)
        val bent = bright.withPointMoved(Channel.RED, 0, CurvePoint(0.0, 20.0))
        val said =
            phrases(
                stage(),
                stage(geometry(turns = 1)),
                stage(geometry(mirrored = true)),
                stage(geometry(mirrored = true, straighten = 2.5)),
                stage(geometry(mirrored = true)),
                stage(geometry(mirrored = true), bright),
                stage(geometry(mirrored = true), bent),
                stage(),
            )
        assertEquals(listOf(Phrase.Unchanged), said[0])
        assertEquals(listOf(Phrase.Turned), said[1])
        assertTrue("${said[2]}", Phrase.Mirrored in said[2])
        assertEquals(Phrase.Straightened(2.5), said[3].first())
        assertEquals(Phrase.StraightenedNot, said[4].first())
        assertEquals(
            listOf(Setting.EXPOSURE to 0.5),
            said[5].map { (it as Phrase.Amount).let { by -> by.setting to by.value } },
        )
        assertEquals(listOf(Phrase.Curve), said[6])
        assertEquals(listOf(Phrase.Reset), said[7])
        assertEquals(emptyList<Words>(), Stage.words(emptyList(), 4000, 3000))
    }

    @Test
    fun `a perspective is told as the photo is seen, and stays with the state it belongs to`() {
        val middle = """{"left":0.3,"top":0.3,"width":0.4,"height":0.4}"""

        fun tilted(perspective: String) =
            """{"mirrored":false,"quarterTurns":1,"straighten":0.0,"crop":$middle,"perspective":$perspective}"""
        val steps = listOf(tilted("{}"), tilted("""{"vertical":40.0}"""), tilted("{}"))
        assertEquals(
            listOf(listOf(Phrase.InPerspective(vertical = 0.0, horizontal = -40.0)), listOf(Phrase.PerspectiveNot)),
            phrases(*steps.map(::stage).toTypedArray()).drop(1),
        )
        history(entry(1, "edited", steps[1].dropLast(1) + ""","adjustments":{}}""")).use {
            val stage = it.stage(0)
            assertTrue(stage.isKnown)
            assertTrue(stage.isSame(stage(steps[1])))
            assertTrue(stage.geometry, """"perspective":{"vertical":40.0}""" in stage.geometry)
        }
    }

    @Test
    fun `a crop is named by its ratio as the photo is displayed`() {
        val whole = stage(geometry(mirrored = true))
        val square = stage(geometry(mirrored = true, crop = """{"left":0.0,"top":0.0,"width":0.75,"height":1.0}"""))
        val free = stage(geometry(mirrored = true, crop = """{"left":0.0,"top":0.0,"width":0.71,"height":0.93}"""))
        assertEquals(
            listOf(listOf(Phrase.CroppedTo(1, 1)), listOf(Phrase.Cropped), listOf(Phrase.CroppedNot)),
            phrases(whole, square, free, whole).drop(1),
        )
    }

    @Test
    fun `what is counted is not listed`() {
        val colour =
            listOf(Setting.EXPOSURE, Setting.CONTRAST, Setting.TINT).fold(Colour.PLAIN) { to, by -> to.with(by, 1.0) }
        val words = Stage.words(listOf(stage(), stage(colour = colour)), 4000, 3000).last()
        assertEquals(2 to 1, words.phrases.size to words.more)
    }

    @Test
    fun `a state from the light behind a RAW stays that, and is sent as such`() {
        val warm = """{"adjustments":{"temperature":40.0},"raw":1}"""
        val lit = Stage(geometry(), warm, isKnown = true)
        assertFalse(lit.isSame(lit.copy(colour = """{"adjustments":{"temperature":40.0}}""")))
        assertTrue(lit.isSame(lit.copy(colour = Colour.of(warm).text)))
        val sent = Json.parseToJsonElement(Stage.steps(listOf(stage(), lit, stage(geometry(turns = 1))), at = 2))
        val raw =
            sent.jsonArray.map {
                it.jsonObject
                    .getValue("edit")
                    .jsonObject["raw"]
                    ?.jsonPrimitive
                    ?.int
            }
        assertEquals("said also where there is none any more", listOf(1, 0), raw)
    }

    @Test
    fun `the steps to send end with the one that shows`() {
        val turned = stage(geometry(turns = 1))
        val sent = Stage.steps(listOf(stage(), turned, stage()), at = 1)
        assertEquals("the way there, back and there again", 3, Regex("\"quarterTurns\"").findAll(sent).count())
        assertTrue(sent, sent.trimEnd('}', ']').substringAfterLast("quarterTurns").startsWith("\":1"))
        assertEquals("[]", Stage.steps(emptyList(), at = 0))
        assertEquals("[]", Stage.steps(listOf(turned), at = 4))
        assertThrows(RuntimeException::class.java) { Stage.steps(listOf(turned), at = -1) }
        assertThrows(RuntimeException::class.java) { Stage.steps(listOf(stage("no edit")), at = 0) }
    }

    @Test
    fun `saved edits say who made them, when, and by which steps`() {
        val steps = """[{"edit":${edit("""{"contrast":5}""")}},{"edit":${edit("""{"contrast":9}""")}}]"""
        history(
            entry(1, "edited", edit("""{"contrast":9}"""), ""","author":{"id":"a","name":"Mia"},"steps":$steps"""),
            entry(2, "reset", null, ""","undone":true"""),
            entry(3, "takenOver", edit("""{"tint":4}""")),
            entry(4, "copied", edit("""{"tint":5}""")),
            entry(5, "undone", edit("""{"tint":4}""")),
            entry(6, "edited", edit("""{"contrast":9}""")),
        ).use { history ->
            val versions = history.versions
            assertEquals((1L..6L).toList(), versions.map { it.id })
            assertEquals(listOf("Mia", null), versions.take(2).map { it.author })
            assertEquals(listOf(false, true), versions.take(2).map { it.isUndone })
            assertEquals(1_777_629_601L, versions[0].createdAt)
            assertEquals(
                listOf(Phrase.Reset, Phrase.TakenOver, Phrase.Copied(), Phrase.Undone, Phrase.Back(1_777_629_601)),
                versions.drop(1).map { it.words.phrases.single() },
            )
            assertEquals(listOf(5.0, 9.0), versions[0].steps.map { (it.words.phrases.single() as Phrase.Amount).value })
            assertEquals(emptyList<History.Step>(), versions[1].steps)

            assertTrue(history.stage(0).isSame(stage(colour = Colour.PLAIN.with(Setting.CONTRAST, 9.0))))
            assertTrue(history.stage(0, step = 0).isSame(stage(colour = Colour.PLAIN.with(Setting.CONTRAST, 5.0))))
            assertTrue(history.stage(1).isSame(stage()))
            assertFalse(history.stage(1).isSame(history.stage(0)))
            assertThrows(RuntimeException::class.java) { history.stage(6) }
            assertThrows(RuntimeException::class.java) { history.stage(1, step = 0) }
        }
    }

    @Test
    fun `what a later app made is told as unknown`() {
        history(entry(1, "edited", edit(more = ""","glow":2""")), entry(2, "edited", edit(more = ""","warp":[1]""")))
            .use {
                assertEquals(listOf(false, false), it.versions.map { version -> version.isKnown })
                assertFalse(it.stage(0).isKnown)
                assertEquals(listOf(Phrase.Unknown), it.versions[0].words.phrases)
            }
    }

    @Test
    fun `a style is named by its preset or look`() {
        fun styled(
            name: String?,
            adjustments: String,
            strength: Int,
        ): String {
            val style = """{"name":$name,"adjustments":$adjustments,"strength":$strength,"exact":true}"""
            return entry(1, "edited", edit()).replace(""""style":null""", """"style":$style""")
        }
        val look = """{"look":{"name":"dusk","strength":100.0}}"""
        val words = { entry: String ->
            history(entry).use {
                (
                    it.versions
                        .single()
                        .words.phrases
                        .first() as Phrase.Styled
                ).style
            }
        }
        val named = StyleWords("Warm", null, isImported = false, isCorrection = false, strength = 40.0, isExact = true)
        assertEquals(named, words(styled("\"Warm\"", """{"tint":3.0}""", 40)))
        assertEquals("dusk" to false, words(styled(null, look, 100)).let { it.look to it.isImported })
        assertNull(words(styled(null, look, 100)).preset)
    }

    @Test
    fun `a history that is none is refused`() {
        for (text in listOf("", "[]", "{}", """{"entries":3}""")) {
            assertThrows(text, RuntimeException::class.java) { History(text, 10, 10) }
        }
        history().use { assertEquals(emptyList<History.Version>(), it.versions) }
        val closed = history().also { it.close() }
        assertThrows(RuntimeException::class.java) { closed.stage(0) }
    }

    @Test
    fun `a tile shows the photo as it was`() {
        val halves =
            ByteArray(40 * 30 * 4) {
                if (it % 4 == 3) {
                    -1
                } else if (it / 4 % 40 >= 20) {
                    90
                } else {
                    0
                }
            }
        val photo = Pixels(40, 30, halves)
        Subject(photo, photo).use { subject ->
            fun corners(stage: Stage) =
                subject.tile(stage, 8, null).bytes.let { bytes ->
                    listOf(0, 7, 7 * 8, 7 * 8 + 7).map { bytes[it * 4].toInt() and 0xff }
                }
            assertEquals(listOf(0, 90, 0, 90), corners(stage()))
            assertEquals(listOf(0, 0, 90, 90), corners(stage(geometry(turns = 1))))
            val bright = corners(stage(colour = Colour.PLAIN.with(Setting.EXPOSURE, 1.0)))
            assertTrue("$bright", bright[1] > 100)
        }
    }

    private val spot = RetouchSpot(0.05, pieces = listOf(RetouchPiece(listOf(Place(0.5, 0.375)), Place(0.2, 0.0))))
    private val spotText = """{"pieces":[{"from":[0.2,0.0],"points":[[0.5,0.375]]}],"radius":0.05}"""

    @Test
    fun `spots stay with the state they belong to, and are sent with it`() {
        history(entry(1, "edited", edit(more = ""","retouch":[$spotText]"""))).use {
            val stage = it.stage(0)
            assertEquals(true to listOf(spot), stage.isKnown to stage.retouch.spots)
            assertFalse(stage.isSame(stage()))
            assertTrue(stage.isSame(stage().copy(retouch = Retouch(listOf(spot)))))
        }
        val steps = Stage.steps(listOf(stage(), stage().copy(retouch = Retouch(listOf(spot))), stage()), at = 2)
        assertTrue(steps, """"retouch":[$spotText]""" in steps)
        assertTrue("that there are none is said, too: $steps", """"retouch":[]""" in steps)
    }

    @Test
    fun `each step says what it did to the spots`() {
        val copied = spot.copy(copies = true)
        val stages = listOf(emptyList(), listOf(spot), List(3) { spot }, listOf(spot), listOf(copied))
        val said = phrases(*stages.map { stage().copy(retouch = Retouch(it)) }.toTypedArray())
        val expected = listOf(Phrase.SpotsAdded(1), Phrase.SpotsAdded(2), Phrase.SpotsRemoved(2), Phrase.SpotChanged)
        assertEquals(expected.map(::listOf), said.drop(1))
    }

    @Test
    fun `eyes stay with the state they belong to, are sent with it and told`() {
        val eye = RedEye(Place(0.4, 0.3), radius = 0.01, least = 1.5)
        val eyeText = """{"at":[0.4,0.3],"least":1.5,"radius":0.01}"""
        history(entry(1, "edited", edit(more = ""","eyes":[$eyeText]"""))).use {
            val stage = it.stage(0)
            assertEquals(true to listOf(eye), stage.isKnown to stage.retouch.eyes)
            assertFalse(stage.isSame(stage()))
            assertTrue(stage.isSame(stage().copy(retouch = Retouch(eyes = listOf(eye)))))
        }
        val moved = eye.copy(at = Place(0.6, 0.3))
        val stages =
            listOf(emptyList(), listOf(eye), List(3) { eye }, listOf(eye), listOf(moved))
                .map { stage().copy(retouch = Retouch(eyes = it)) }
        val steps = Stage.steps(stages + stage(), at = stages.size)
        assertTrue(steps, """"eyes":[$eyeText]""" in steps)
        assertTrue("that there are none is said, too: $steps", """"eyes":[]""" in steps)
        val expected = listOf(Phrase.EyesAdded(1), Phrase.EyesAdded(2), Phrase.EyesRemoved(2), Phrase.EyeChanged)
        assertEquals(expected.map(::listOf), phrases(*stages.toTypedArray()).drop(1))
    }

    @Test
    fun `a tile has the spots of its state`() {
        val dust =
            ByteArray(400 * 300 * 4) {
                val (x, y) = it / 4 % 400 to it / 4 / 400
                if (it % 4 == 3) {
                    -1
                } else if (x in 190..209 && y in 140..159) {
                    10
                } else {
                    100
                }
            }
        val photo = Pixels(400, 300, dust)
        Subject(photo, photo).use { subject ->
            fun middle(stage: Stage) = subject.tile(stage, 30, null).bytes[(15 * 30 + 15) * 4].toInt()
            assertTrue(middle(stage()) < 50)
            assertEquals(100, middle(stage().copy(retouch = Retouch(listOf(spot)))))
        }
    }
}
