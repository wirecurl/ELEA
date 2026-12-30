package elea.engine

import elea.core.Mask
import elea.core.Place
import elea.core.Retouch
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs

private const val SHA = "abababababababababababababababababababababababababababababababab"

class LooksTest {
    private val presets =
        """
        [{"id": "1", "name": "Warm", "group": "Mine", "adjustments": {"temperature": 30.0}, "createdAt": "…",
          "notes": [{"kind": "profile", "detail": "Vivid"}, {"kind": "grain"}]},
         {"id": "2", "name": "Swap", "group": null, "notes": [],
          "adjustments": {"look": {"name": "Swap", "lut": "$SHA", "strength": 100.0}}},
         {"id": "3", "name": "Later", "group": null, "notes": [], "adjustments": {"sparkle": 5}}]
        """
    private val offers = Offers(presets)
    private val subject = Subject(grey(40, 30, 90), grey(16, 12, 40))

    @After
    fun close() {
        offers.close()
        subject.close()
    }

    private fun grey(
        width: Int,
        height: Int,
        value: Int,
    ) = Pixels(width, height, ByteArray(width * height * 4) { if (it % 4 == 3) -1 else value.toByte() })

    /** As in a photo without any exposure. */
    private val newest = Colour.PLAIN.exposing(emptyList(), editing = 12)

    private fun sitting(
        own: String = "{}",
        turns: Int = 0,
        of: Subject = subject,
        exposing: Exposing = newest,
    ): Sitting = Sitting(of, own, edit(turns), 400, 300, side = 8, exposing)

    private fun edit(turns: Int = 0): String {
        val crop = """{"left":0.0,"top":0.0,"width":1.0,"height":1.0}"""
        return """{"mirrored":false,"quarterTurns":$turns,"straighten":0.0,"crop":$crop}"""
    }

    /** Exchanges red and blue. */
    private fun swap(): LookTable {
        val corners = (0..7).flatMap { listOf(it shr 2 and 1, it shr 1 and 1, it and 1) }
        val numbers = listOf(0, 0, 0, 1, 1, 1) + corners
        val bytes = ByteBuffer.allocate(12 + numbers.size * 4).order(ByteOrder.LITTLE_ENDIAN)
        bytes.put("ELUT".toByteArray()).putInt(3).putInt(2)
        numbers.forEach { bytes.putFloat(it.toFloat()) }
        return checkNotNull(LookTable.of(SHA, bytes.array()))
    }

    @Test
    fun `the correction, the built-in looks and the presets are offered`() {
        assertTrue(offers.all.first().isCorrection)
        val (looks, own) = offers.all.drop(1).partition { it.look != null }
        assertEquals("clear" to "look:clear", looks.first().let { it.look to it.id })
        assertTrue(looks.size > 10 && looks.none { it.isCorrection })
        assertEquals(listOf("Warm" to "Mine", "Swap" to null), own.map { it.name to it.group })
        assertEquals(listOf(Offer.Note("profile", "Vivid"), Offer.Note("grain")), own[0].notes)
        assertEquals(listOf(null, SHA), own.map { it.table })
        assertEquals("one of a later app", 1, offers.later)
        Offers("no list").use { assertEquals(1 + looks.size, it.all.size) }
    }

    @Test
    fun `a look is laid on what the user set, is made weaker and comes off again`() {
        val own = Colour.PLAIN.with(Setting.TINT, 7.0)
        assertNull(own.style)
        assertNull(offers.idIn(own))
        val laid = sitting(own.own).use { own.with(checkNotNull(it.fitting(offers, "1", null))) }
        assertEquals("1", offers.idIn(laid))
        assertEquals(
            Style(name = "Warm", isCorrection = false, isExact = false, strength = 100.0, isMixable = true),
            laid.style,
        )
        assertEquals(own.own, laid.own)

        val weaker = laid.withStrength(40.0)
        assertEquals(40.0, weaker.style?.strength)
        assertNotEquals(laid.adjustments, weaker.adjustments)
        assertEquals("it is as strong as before", laid, weaker.withStrength(100.0))
        val exact = weaker.withExactStyle()
        assertEquals(true to 40.0, exact.style?.let { it.isExact to it.strength })
        assertEquals("40 % of it", 12.0, exact[Setting.TEMPERATURE], 1e-9)
        assertEquals(own, exact.withoutStyle())
        assertEquals(own, own.withStrength(10.0).withExactStyle())
    }

    @Test
    fun `the correction brightens a dark photo`() {
        val laid = sitting().use { Colour.PLAIN.with(checkNotNull(it.fitting(offers, "auto", null)), 50.0) }
        assertEquals(true to 50.0, laid.style?.let { it.isCorrection to it.strength })
        assertTrue("${laid.adjustments}", laid[Setting.EXPOSURE] > 0)
        assertEquals("auto", offers.idIn(laid))
    }

    @Test
    fun `an exposure of the correction changes light as one of the photo would`() {
        fun processOf(exposing: Exposing) =
            sitting(exposing = exposing).use { sitting ->
                Colour.PLAIN.with(checkNotNull(sitting.fitting(offers, "auto", null))).process
            }
        assertEquals("2", processOf(newest))
        assertNull("the server knows only the old one", processOf(Colour.PLAIN.exposing(emptyList(), editing = 11)))
        val masks = listOf(Mask(adjustments = mapOf("exposure" to 1.0)))
        assertNull("its masks have an old one", processOf(Colour.PLAIN.exposing(masks, editing = 12)))
    }

    @Test
    fun `an imported look needs its table`() {
        swap().use { table ->
            sitting().use { sitting ->
                assertNull(sitting.fitting(offers, "2", null))
                assertNull("there is none", sitting.fitting(offers, "3", table))
                val laid = Colour.PLAIN.with(checkNotNull(sitting.fitting(offers, "2", table)))
                assertEquals(SHA, LookTable.neededBy(laid.adjustments))
                assertEquals("Swap" to "Swap", laid.style?.let { it.name to it.look })

                assertNull(Development.of(laid.adjustments, Space.SRGB, null, null))
                val pixel = byteArrayOf(-56, 0, 0, -1)
                val development =
                    checkNotNull(Development.of(laid.withExactStyle().adjustments, Space.SRGB, null, null, table))
                development.use { it.draw(pixel, Rows(0, 1, 1, 1)) }
                val (red, _, blue) = pixel.map { it.toInt() and 0xff }
                assertTrue("$red, $blue", red < 5 && abs(blue - 200) < 5)
            }
        }
        val other = """{"look": {"name": "Swap", "lut": "${"cd".repeat(32)}", "strength": 100.0}}"""
        swap().use { assertNull("the table of another", Development.of(other, Space.SRGB, null, null, it)) }
        assertNull(LookTable.neededBy("""{"look": {"name": "dusk", "strength": 100.0}}"""))
        assertNull(LookTable.of(SHA, "no table".toByteArray()))
    }

    /** The [offer] as somebody chose it on a bright photo. */
    private fun chosen(
        offer: String,
        table: LookTable? = null,
    ): Colour =
        Subject(grey(40, 30, 210), grey(16, 12, 210)).use { bright ->
            sitting(of = bright).use { Colour.PLAIN.with(checkNotNull(it.fitting(offers, offer, table)), 60.0) }
        }

    @Test
    fun `a look of one photo is fitted to another as if it was chosen there`() {
        val own = Colour.PLAIN.with(Setting.TINT, 7.0)
        val shown = Shown(edit(turns = 1), 400, 300)
        val thumbnail = grey(16, 12, 40)
        assertNull(own.pattern)
        for (offer in listOf("auto", "look:clear", "1")) {
            val there =
                sitting(own.own, turns = 1).use { own.with(checkNotNull(it.fitting(offers, offer, null)), 60.0) }
            val pattern = checkNotNull(chosen(offer).pattern)
            assertFalse(pattern.isExact)
            assertNull(pattern.tableFor(own))
            assertEquals(offer, there, own.with(pattern, newest, shown, thumbnail))
            assertEquals("in the place of another", there, there.with(pattern, newest, shown, thumbnail))
            assertNull("by nothing", own.with(pattern, newest, shown))
        }
        val auto = checkNotNull(chosen("auto").pattern)
        assertNotEquals(chosen("auto").adjustments, Colour.PLAIN.with(auto, newest, shown, thumbnail)?.adjustments)
    }

    @Test
    fun `an exact look is laid on another photo as it is`() {
        val own = Colour.PLAIN.with(Setting.TINT, 7.0)
        val pattern = checkNotNull(chosen("1").withExactStyle().pattern)
        assertTrue(pattern.isExact)
        val laid = checkNotNull(own.with(pattern, newest))
        assertEquals("60 % of it", 18.0, laid[Setting.TEMPERATURE], 1e-9)
        assertEquals(own, laid.withoutStyle())
        swap().use { table ->
            val imported = checkNotNull(chosen("2", table).withExactStyle().pattern)
            assertNull(imported.tableFor(own))
            assertEquals(SHA, own.with(imported, newest)?.let { LookTable.neededBy(it.adjustments) })
        }
    }

    @Test
    fun `an imported look needs its table to be fitted to another photo`() {
        val shown = Shown(edit(), 400, 300)
        swap().use { table ->
            val pattern = checkNotNull(chosen("2", table).pattern)
            assertEquals(SHA, pattern.tableFor(Colour.PLAIN))
            assertNull(Colour.PLAIN.with(pattern, newest, shown, grey(16, 12, 40)))
            val there =
                sitting().use { Colour.PLAIN.with(checkNotNull(it.fitting(offers, "2", table)), 60.0) }
            assertEquals(there, Colour.PLAIN.with(pattern, newest, shown, grey(16, 12, 40), table))
        }
    }

    @Test
    fun `it says which looks it knows, and what is left without them`() {
        fun look(field: String) = """{"tint":5.0,"look":{$field,"strength":100.0}}"""
        val table = """"name":"Swap","lut":"$SHA""""
        listOf("{}", look(""""name":"dusk""""), look(table)).forEach { assertTrue(it, Development.knows(it)) }
        listOf("", look(""""name":"glow"""")).forEach { assertFalse(it, Development.knows(it)) }
        val colour = Colour.of("""{"adjustments":${look(table)}}""")
        assertEquals(Colour.PLAIN.with(Setting.TINT, 5.0), colour.withoutLook())
        assertEquals(Colour.PLAIN, Colour.PLAIN.withoutLook())
    }

    @Test
    fun `a tile is the photo in the look`() {
        val plain = sitting().use { it.tile(null, null) }
        assertEquals(8 to 8, plain.width to plain.height)
        assertArrayEquals(grey(8, 8, 90).bytes, plain.bytes)
        val warm = sitting().use { it.tile(checkNotNull(it.fitting(offers, "1", null)), null) }
        val (red, _, blue) = warm.bytes.take(3).map { it.toInt() and 0xff }
        assertTrue("$red, $blue", red > blue)
    }

    @Test
    fun `a tile has the spots of the photo`() {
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
        val spot = RetouchSpot(0.05, pieces = listOf(RetouchPiece(listOf(Place(0.5, 0.375)), Place(0.2, 0.0))))
        Subject(Pixels(400, 300, dust), grey(16, 12, 40)).use { photo ->
            fun middle(spots: List<RetouchSpot>): Int {
                val tile =
                    Sitting(photo, "{}", edit(), 4000, 3000, side = 30, newest, Retouch(spots)).use {
                        it.tile(null, null)
                    }
                return tile.bytes[(15 * 30 + 15) * 4].toInt()
            }
            assertTrue(middle(emptyList()) < 50)
            assertEquals(100, middle(listOf(spot)))
        }
    }

    @Test
    fun `a tile is turned as the photo is`() {
        val size = 40 * 30
        val halves = ByteArray(size * 4) { if (it % 4 == 3 || it / 4 % 40 >= 20) -1 else 0 }
        Subject(Pixels(40, 30, halves), grey(16, 12, 40)).use { photo ->
            fun corners(turns: Int): List<Int> {
                val tile = sitting(turns = turns, of = photo).use { it.tile(null, null) }.bytes
                return listOf(0, 7, 7 * 8, 7 * 8 + 7).map { tile[it * 4].toInt() and 0xff }
            }
            assertEquals("light on the right", listOf(0, 255, 0, 255), corners(0))
            assertEquals("light below", listOf(0, 0, 255, 255), corners(1))
        }
        val failure = runCatching { Sitting(subject, "{}", "{}", 400, 300, side = 8, newest) }.exceptionOrNull()
        assertTrue("$failure", failure is RuntimeException)
    }

    @Test
    fun `a preset can leave out what is right for one photo only`() {
        assertEquals("""{"contrast":5.0}""", Colour.withoutExposure("""{"contrast": 5, "exposure": 1, "tint": 3}"""))
        assertEquals("{}", Colour.withoutExposure("""{"temperature": 3}"""))
    }

    @Test
    fun `what a later app laid on in a way of its own keeps its strength`() {
        val later =
            Colour.of(
                """
                {"adjustments": {"contrast": 5.0}, "style": {"strength": 50.0, "adjustments": {"contrast": 10.0},
                 "fitted": {"contrast": 10.0, "sparkle": 1}}}
                """,
            )
        assertFalse(checkNotNull(later.style).isMixable)
        assertEquals(later, later.withStrength(70.0))
        assertNotNull(later.withoutStyle())
    }
}
