package elea.engine

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertThrows
import org.junit.Test

class ColourTest {
    @Test
    fun `each setting is the one of its name`() {
        val names =
            listOf("exposure", "contrast", "highlights", "shadows", "whites", "blacks", "evenLight") +
                listOf("temperature", "tint", "vibrance", "saturation")
        Setting.entries.zip(names) { setting, name ->
            val colour = Colour.PLAIN.with(setting, 3.0)
            assertEquals("""{"$name":3.0}""", colour.adjustments)
            assertEquals(3.0, colour[setting], 0.0)
            assertEquals(3.0, Setting.entries.sumOf { colour[it] }, 0.0)
            assertEquals(Colour.PLAIN, colour.with(setting, 0.0))
        }
        assertEquals(names.size, Setting.entries.size)
    }

    @Test
    fun `values stay within what the settings and the server allow`() {
        for (setting in Setting.entries) {
            assertEquals(setting.range.start, Colour.PLAIN.with(setting, -1000.0)[setting], 0.0)
            assertEquals(setting.range.endInclusive, Colour.PLAIN.with(setting, 1000.0)[setting], 0.0)
            assertEquals(0.0, Colour.PLAIN.with(setting, Double.NaN)[setting], 0.0)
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
        for (setting in listOf(-1, Setting.entries.size)) {
            assertThrows(RuntimeException::class.java) { Native.withAmount("{}", setting, 1.0) }
        }
    }
}
