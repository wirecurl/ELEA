package elea.engine

import elea.core.Mask
import kotlinx.serialization.json.jsonObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicInteger

internal val Colour.process
    get() = FORMAT.parseToJsonElement(adjustments).jsonObject["process"]?.toString()

class ColourTest {
    private val ranges = ColourRange.entries.flatMap { of -> ColourPart.entries.map { RangePart(of, it) } }
    private val tones = Tone.entries.flatMap { of -> ColourPart.entries.map { TonePart(of, it) } }
    private val all = Setting.entries + ranges + tones

    @Test
    fun `each setting is the one of its name`() {
        fun fields(vararg names: String) = names.map { """{"$it":3.0}""" }
        val plain =
            fields("exposure", "contrast", "highlights", "shadows", "whites", "blacks", "evenLight") +
                fields("temperature", "tint", "vibrance", "saturation", "texture", "clarity", "dehaze") +
                fields("amount", "radius", "protection").map { "{\"sharpness\":$it}" } + fields("noise", "colorNoise") +
                fields("amount", "midpoint", "feather", "roundness").map { "{\"vignette\":$it}" } +
                fields("amount", "size", "roughness").map { "{\"grain\":$it}" }
        val parts = fields("hue", "saturation", "luminance")
        val colours = listOf("red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta")
        val expected =
            plain + fields("balance", "blending").map { """{"grading":$it}""" } +
                colours.flatMap { name -> parts.map { """{"ranges":{"$name":$it}}""" } } +
                listOf("shadows", "midtones", "highlights", "global")
                    .flatMap { name -> parts.map { """{"grading":{"$name":$it}}""" } }
        assertEquals(expected.size, all.size)
        for ((setting, adjustments) in all.zip(expected)) {
            val colour = Colour.PLAIN.with(setting, 3.0)
            assertEquals(adjustments, colour.adjustments)
            for (each in all) assertEquals("$each", if (each == setting) 3.0 else each.neutral, colour[each], 0.0)
            assertEquals(Colour.PLAIN, colour.with(setting, setting.neutral))
        }
    }

    @Test
    fun `what comes before and last is no part of what changes light and colour`() {
        val brighter = Colour.PLAIN.with(Setting.EXPOSURE, 1.0)
        val finished = brighter.with(Setting.VIGNETTE, -20.0).with(Setting.GRAIN, 30.0).with(Setting.GRAIN_SIZE, 60.0)
        assertEquals(brighter, finished.developing())
        val refined = finished.with(Setting.SHARPNESS, 40.0).with(Setting.SHARPNESS_RADIUS, 2.0)
        assertEquals(brighter, refined.with(Setting.NOISE, 20.0).with(Setting.COLOUR_NOISE, 5.0).developing())
        for (setting in listOf(Setting.GRAIN, Setting.SHARPNESS_RADIUS, Setting.NOISE)) {
            assertEquals(Colour.PLAIN, Colour.PLAIN.with(setting, 3.0).developing())
        }
    }

    @Test
    fun `an exposure is a new one where there was none, and as the one there is else`() {
        val old = Colour.PLAIN.with(Setting.EXPOSURE, 1.0)
        assertNull(old.process)
        val darker = Colour.PLAIN.with(Setting.EXPOSURE, -1.0, Colour.PLAIN.exposing(emptyList(), editing = 12))
        assertEquals("2", darker.process)
        assertNull(Colour.PLAIN.with(Setting.EXPOSURE, -1.0, Colour.PLAIN.exposing(emptyList(), editing = 11)).process)
        assertNull(old.with(Setting.EXPOSURE, -1.0, old.exposing(emptyList(), editing = 12)).process)
        assertEquals("2", darker.with(Setting.EXPOSURE, 1.0).process)
        val none = darker.with(Setting.EXPOSURE, 0.0)
        assertEquals(Colour.PLAIN, none.settled(emptyList(), darker.exposing(emptyList(), editing = 12)))
    }

    @Test
    fun `the exposed masks of a photo have its light tell how`() {
        val masks = listOf(Mask(), Mask(adjustments = mapOf("exposure" to -1.0)))
        val first = Colour.PLAIN.exposing(emptyList(), editing = 12)
        val masked = Colour.PLAIN.settled(masks, first)
        assertEquals("2", masked.process)
        assertEquals("{\"process\":2}", masked.developing().adjustments)
        assertEquals("one without an exposure needs none", Colour.PLAIN, Colour.PLAIN.settled(masks.take(1), first))
        val old = Colour.PLAIN.exposing(masks, editing = 12)
        assertNull("they were there before", masked.with(Setting.EXPOSURE, 1.0).settled(masks, old).process)
    }

    @Test
    fun `values stay within what the settings and the server allow`() {
        for (setting in all) {
            assertEquals(setting.range.start, Colour.PLAIN.with(setting, -1000.0)[setting], 0.0)
            assertEquals(setting.range.endInclusive, Colour.PLAIN.with(setting, 1000.0)[setting], 0.0)
            assertEquals(setting.neutral, Colour.PLAIN.with(setting, Double.NaN)[setting], 0.0)
        }
    }

    @Test
    fun `what only a later app knows is told apart, whatever is done to the rest`() {
        val known = """{"adjustments": {"contrast": 5.0}, "style": {"strength": 50.0, "fitted": {"contrast": 10.0}}}"""
        for (text in listOf("{}", known)) assertTrue(text, Colour.of(text).isAllKnown)
        val later =
            listOf(
                """{"adjustments": {"haze": 5}}""",
                """{"adjustments": {"contrast": 5.0, "grain": {"amount": 5.0, "colour": 1}}}""",
                known.replace("50.0", """50.0, "grain": 2"""),
            )
        for (text in later) {
            val colour = Colour.of(text)
            assertFalse(text, colour.isAllKnown)
            assertFalse(text, colour.with(Setting.CLARITY, 3.0).isAllKnown)
        }
    }

    @Test
    fun `what is changed by hand is changed under the style too, and what a later version wrote stays`() {
        val before =
            """
            {"style": {"strength": 50.0, "grain": 5, "adjustments": {"look": {"name": "dusk", "strength": 100.0}},
              "fitted": {"look": {"name": "dusk", "strength": 100.0}}},
             "adjustments": {"look": {"name": "dusk", "strength": 50.0}, "haze": {"amount": 12}}}
            """
        val after = Colour.of(before).with(Setting.CONTRAST, 12.0)
        val expected =
            """
            {"adjustments": {"contrast": 12.0, "haze": {"amount": 12}, "look": {"name": "dusk", "strength": 50.0}},
             "style": {"adjustments": {"look": {"name": "dusk", "strength": 100.0}}, "grain": 5, "strength": 50.0,
              "own": {"contrast": 12.0}, "fitted": {"contrast": 12.0, "look": {"name": "dusk", "strength": 100.0}}}}
            """
        assertEquals(Colour.of(expected), after)
        assertEquals("taken back, it is as before", Colour.of(before), after.with(Setting.CONTRAST, 0.0))
        assertNotEquals(Colour.of(before), after)
    }

    @Test
    fun `the order of the fields does not matter, and what is no light and colour is that of the file`() {
        assertEquals(
            Colour.of("""{"adjustments": {"tint": 1.0, "contrast": 2.0}}"""),
            Colour.of("""{"adjustments": {"contrast": 2.0, "tint": 1.0}, "style": null}"""),
        )
        for (text in listOf("{}", "", "[1", """{"adjustments": {}}""")) assertEquals(Colour.PLAIN, Colour.of(text))
        assertEquals("{}", Colour.PLAIN.adjustments)
    }

    @Test
    fun `a setting there is not is refused`() {
        val exposing = Colour.PLAIN.exposing(emptyList(), editing = 0).text
        for (setting in listOf(-1, all.size)) {
            assertThrows(RuntimeException::class.java) { Native.withAmount("{}", setting, 1.0, exposing) }
        }
        assertThrows(RuntimeException::class.java) { Native.curve("{}", Channel.entries.size) }
        assertThrows(RuntimeException::class.java) { Native.has("{}", Section.entries.size) }
        assertThrows(RuntimeException::class.java) {
            Colour.PLAIN.withPointMoved(Channel.ALL, -1, CurvePoint(1.0, 1.0))
        }
    }

    @Test
    fun `a curve is bent by its points, each channel for itself`() {
        val ends = listOf(CurvePoint(0.0, 0.0), CurvePoint(255.0, 255.0))
        for ((channel, name) in Channel.entries.zip(listOf("master", "red", "green", "blue"))) {
            assertEquals(ends, Colour.PLAIN.curve(channel))
            val bent = checkNotNull(Colour.PLAIN.withPoint(channel, CurvePoint(100.0, 150.0)))
            val points = """[{"x":0.0,"y":0.0},{"x":100.0,"y":150.0},{"x":255.0,"y":255.0}]"""
            assertEquals("""{"curves":{"$name":$points}}""", bent.adjustments)
            assertEquals(1, Channel.entries.count { bent.curve(it) != ends })
        }

        val bent = checkNotNull(Colour.PLAIN.withPoint(Channel.ALL, CurvePoint(100.0, 150.0)))
        val line = bent.curveLine(Channel.ALL)
        assertEquals(ends, listOf(line.first(), line.last()))
        assertTrue(line.any { it.y > it.x + 40 })
        assertNull("too close to another", bent.withPoint(Channel.ALL, CurvePoint(102.0, 9.0)))
        val moved = bent.withPointMoved(Channel.ALL, 1, CurvePoint(300.0, 60.0)).curve(Channel.ALL)
        assertEquals("up to the next one", CurvePoint(251.0, 60.0), moved[1])
        val split = checkNotNull(bent.withCurveSplit(Channel.ALL))
        assertEquals(4, split.curve(Channel.ALL).size)
        assertEquals(bent, split.withoutPoint(Channel.ALL, 2))
        for (end in listOf(0, 2)) assertEquals(bent, bent.withoutPoint(Channel.ALL, end))
        assertEquals(Colour.PLAIN, bent.withoutPoint(Channel.ALL, 1))

        val shorter = Colour.PLAIN.withPointMoved(Channel.ALL, 0, CurvePoint(30.0, 30.0))
        assertTrue("level before its first point", shorter.has(Section.CURVES))
        assertEquals(CurvePoint(30.0, 30.0), shorter.curve(Channel.ALL).first())
        assertEquals(Colour.PLAIN, shorter.withPointMoved(Channel.ALL, 0, CurvePoint(0.0, 0.0)))
    }

    @Test
    fun `a section is taken back as a whole and leaves the others`() {
        val bent = checkNotNull(Colour.PLAIN.with(Setting.CONTRAST, 5.0).withPoint(Channel.RED, CurvePoint(90.0, 80.0)))
        val ranged = bent.with(RangePart(ColourRange.AQUA, ColourPart.HUE), 4.0)
        val whole = ranged.with(TonePart(Tone.ALL, ColourPart.LUMINANCE), 4.0).with(Setting.BLENDING, 0.0)
        for (section in Section.entries) {
            assertTrue(whole.has(section))
            val without = whole.without(section)
            assertEquals(Section.entries - section, Section.entries.filter { without.has(it) })
        }
        assertEquals(ranged, whole.without(Section.GRADING))
        assertFalse(Colour.PLAIN.with(Setting.TINT, 1.0).has(Section.RANGES))
    }

    @Test
    fun `is read by the controls and by what draws it at the same time`() {
        val threads = Executors.newFixedThreadPool(2)
        try {
            val style = """{"name": "Film", "strength": 50.0, "adjustments": {"contrast": 2.0}}"""
            val colours = List(2000) { Colour.of("""{"adjustments": {"exposure": 1.0}, "style": $style}""") }
            val arrived = AtomicInteger()
            val readers =
                List(2) {
                    threads.submit<List<Pair<DoubleArray, Style?>>> {
                        colours.mapIndexed { index, colour ->
                            arrived.incrementAndGet()
                            while (arrived.get() < 2 * (index + 1)) Thread.onSpinWait()
                            colour.amounts to colour.style
                        }
                    }
                }
            val (one, other) = readers.map { it.get(1, TimeUnit.MINUTES) }
            for ((first, second) in one.zip(other)) {
                val (amounts, found) = first
                val (otherAmounts, otherFound) = second
                // Where each thread works out its own, one of them may also find it half done and crash.
                assertSame(amounts, otherAmounts)
                assertSame(checkNotNull(found), otherFound)
            }
        } finally {
            threads.shutdownNow()
        }
    }
}
