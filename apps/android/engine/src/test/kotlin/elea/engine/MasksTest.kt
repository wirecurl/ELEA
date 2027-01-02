package elea.engine

import elea.core.BrightnessRange
import elea.core.BrushStroke
import elea.core.Circle
import elea.core.Gradient
import elea.core.Joining
import elea.core.Mask
import elea.core.MaskKind
import elea.core.MaskPart
import elea.core.Place
import elea.core.Subject
import elea.core.SubjectKind
import elea.core.TintRange
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.math.abs
import kotlin.math.pow
import kotlin.math.sqrt

private const val WIDTH = 400
private const val HEIGHT = 300
private const val ALL = """{"left":0.0,"top":0.0,"width":1.0,"height":1.0}"""
private const val MAP = "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a"
private const val SKY = "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b"
private const val PLAIN = """{"mirrored":false,"quarterTurns":0,"straighten":0.0,"crop":$ALL}"""

class MasksTest {
    private val whole = Rows(0, HEIGHT, WIDTH, HEIGHT)

    /** Dark on its left, bright on its right, and a little yellow. */
    private val photo =
        ByteArray(WIDTH * HEIGHT * 4) {
            val isDark = it / 4 % WIDTH < WIDTH / 2
            when (it % 4) {
                3 -> 255
                2 -> if (isDark) 30 else 180
                else -> if (isDark) 40 else 210
            }.toByte()
        }

    /** The upper half of a photo. */
    private val upper = Mask(gradient = Gradient(Place(0.0, 0.3), Place(0.0, 0.4)))
    private val round = Mask(circle = Circle(Place(0.5, 0.375), Place(0.2, 0.1), feather = 50.0))
    private val stroke = BrushStroke(radius = 0.05, softness = 0.0, points = listOf(Place(0.2, 0.2), Place(0.6, 0.2)))

    private fun drawn(
        masks: List<Mask>,
        brightness: BrightnessMap? = null,
        tints: TintMap? = null,
    ) = photo.copyOf().also { pixels ->
        MaskPlaces(WIDTH, HEIGHT).use { places ->
            val development =
                Development.of("{}", Space.SRGB, null, null, masks = PhotoMasks(masks, places, brightness, tints))
            checkNotNull(development).use { it.draw(pixels, whole) }
        }
    }

    private fun ByteArray.at(
        x: Int,
        y: Int,
    ) = this[(y * WIDTH + x) * 4].toInt() and 0xff

    private fun Cells.at(
        x: Int,
        y: Int,
    ) = bytes[y * width + x].toInt() and 0xff

    private fun brightnessMap() = BrightnessMap(WIDTH, HEIGHT, Space.SRGB).also { it.add(photo, whole) }

    private fun assertNear(
        expected: Place,
        actual: Place,
    ) = assertTrue("$actual", abs(expected.x - actual.x) < 1e-6 && abs(expected.y - actual.y) < 1e-6)

    @Test
    fun `a mask changes its part of the photo alone, and nothing as long as it is neutral`() {
        assertArrayEquals(photo, drawn(listOf(upper, round)))
        val darker = drawn(listOf(upper.with(Setting.EXPOSURE, -1.0)))
        assertTrue(darker.at(300, 20) < 200)
        assertEquals(210, darker.at(300, 280))
    }

    @Test
    fun `a brightness range takes effect with the map of the photo`() {
        val bright =
            Mask(strokes = listOf(stroke), inverted = true)
                .with(Setting.EXPOSURE, -1.0)
                .copy(brightness = BrightnessRange(60.0, 100.0))
        assertArrayEquals("not without it", photo, drawn(listOf(bright)))
        brightnessMap().use { map ->
            val darker = drawn(listOf(bright), map)
            assertEquals(40, darker.at(20, 250))
            assertTrue(darker.at(380, 250) < 200)
            MaskPlaces(WIDTH, HEIGHT).use { places ->
                assertEquals(255, places.area(bright, 0, null, null, null).at(20, 250))
                val area = places.area(bright, 0, null, map, null)
                assertEquals(0 to 255, area.at(20, 250) to area.at(380, 250))
            }
            assertEquals(WIDTH to HEIGHT, map.texture().run { width to height })
        }
    }

    @Test
    fun `a mask is left everywhere but in what is so bright`() {
        val dark =
            Mask(strokes = listOf(stroke), inverted = true)
                .with(Setting.EXPOSURE, -1.0)
                .copy(brightness = BrightnessRange(0.0, 40.0, inverted = true))
        brightnessMap().use { map ->
            val darker = drawn(listOf(dark), map)
            assertEquals(40, darker.at(20, 250))
            assertTrue(darker.at(380, 250) < 200)
        }
    }

    @Test
    fun `a further shape adds to a mask or takes away from it`() {
        MaskPlaces(WIDTH, HEIGHT).use { places ->
            val area = { mask: Mask -> places.area(mask, 0, null, null, null) }
            val within = MaskPart(subtracts = true, inverted = true, circle = round.circle)
            val kept = area(upper.copy(parts = listOf(within)))
            val alone =
                area(upper).bytes.zip(area(round).bytes) { one, other ->
                    minOf(one.toInt() and 0xff, other.toInt() and 0xff)
                }
            assertTrue(kept.bytes.indices.all { (kept.bytes[it].toInt() and 0xff) <= alone[it] })
            assertTrue(kept.bytes.any { it.toInt() != 0 })
            val rest = area(upper.copy(parts = listOf(within)).opposite())
            assertTrue(
                kept.bytes.indices.all {
                    (kept.bytes[it].toInt() and 0xff) + (rest.bytes[it].toInt() and 0xff) in 255..256
                },
            )
        }
    }

    @Test
    fun `a mask is left in a colour with the map of the photo`() {
        val wall = pixelsOf(210, 210, 180)
        val yellow = (tintOf(wall, Part(0, 0, 5, 5), Space.SRGB) as Chosen).what
        assertEquals(TintRange.USUAL, yellow.tolerance, 0.0)
        assertEquals(6, yellow.rows.size)
        val blue = (tintOf(pixelsOf(60, 90, 200), Part(0, 0, 5, 5), Space.SRGB) as Chosen).what
        assertTrue("${blue.swatch}", blue.swatch and 0xff > blue.swatch shr 16 and 0xff)
        val darker = Mask(strokes = listOf(stroke), inverted = true).with(Setting.EXPOSURE, -1.0)
        assertArrayEquals("not without it", photo, drawn(listOf(darker.copy(color = yellow))))
        TintMap(WIDTH, HEIGHT, Space.SRGB).use { map ->
            map.add(photo, whole)
            assertTrue(drawn(listOf(darker.copy(color = yellow)), tints = map).at(380, 250) < 200)
            assertArrayEquals(photo, drawn(listOf(darker.copy(color = blue)), tints = map))
            MaskPlaces(WIDTH, HEIGHT).use { places ->
                assertEquals(255, places.area(darker.copy(color = blue), 0, null, null, null).at(380, 250))
                assertEquals(0, places.area(darker.copy(color = blue), 0, null, null, map).at(380, 250))
                assertEquals(255, places.area(darker.copy(color = yellow), 0, null, null, map).at(380, 250))
            }
            val texture = map.texture()
            assertEquals("one half for each", 0, texture.height % 2)
        }
    }

    private fun pixelsOf(vararg colour: Int) = ByteArray(100) { (colour + 255)[it % 4].toByte() }

    @Test
    fun `there is a table for the photo and for each mask that changes something`() {
        MaskPlaces(WIDTH, HEIGHT).use { places ->
            val masks = PhotoMasks(listOf(round, upper.with(Setting.CONTRAST, 50.0)), places, null, null)
            checkNotNull(Development.of("{}", Space.SRGB, null, null, masks = masks)).use {
                assertFalse(it.texture().texels.contentEquals(it.texture(1).texels))
                assertThrows(RuntimeException::class.java) { it.texture(2) }
            }
        }
    }

    @Test
    fun `a stroke shows where it is while it is drawn as well as afterwards`() {
        MaskPlaces(WIDTH, HEIGHT).use { places ->
            val before = places.coverage(round).without
            assertEquals(WIDTH to HEIGHT, before.width to before.height)
            val drawn = places.area(round, 0, stroke, null, null)
            assertEquals(0 to 255, before.at(100, 80) to drawn.at(100, 80))
            assertArrayEquals(places.coverage(round.copy(strokes = listOf(stroke))).without.bytes, drawn.bytes)
            assertNull("which is all of it", places.coverage(round).with)
        }
        MaskPlaces(WIDTH, HEIGHT).use { places ->
            val within = MaskPart(subtracts = true, inverted = true)
            val whole = Mask(strokes = listOf(stroke), inverted = true, parts = listOf(within))
            val drawn = places.area(whole, 1, stroke.copy(radius = 0.1), null, null)
            assertEquals("the next shape leaves it only there", 0 to 255, drawn.at(20, 250) to drawn.at(100, 105))
            assertEquals(0, places.area(whole, 1, null, null, null).at(100, 105))
        }
        val closed = MaskPlaces(WIDTH, HEIGHT).also { it.close() }
        assertThrows(RuntimeException::class.java) { closed.coverage(round) }
    }

    @Test
    fun `settings are added in their ranges and gone when they are neutral`() {
        val mask = round.with(Setting.EXPOSURE, -9.0).with(Setting.DEHAZE, 20.0)
        assertEquals(-5.0 to 20.0, mask[Setting.EXPOSURE] to mask[Setting.DEHAZE])
        assertTrue(mask.changesDetail && !mask.isNeutral)
        assertEquals(round, mask.with(Setting.EXPOSURE, 0.0).with(Setting.DEHAZE, 0.0))
        assertThrows(IllegalArgumentException::class.java) { round.with(Setting.VIBRANCE, 5.0) }
        for (setting in MASK_SETTINGS) {
            val value = setting.range.endInclusive
            assertFalse("$setting", photo.contentEquals(drawnWithMaps(upper.with(setting, value))))
        }
    }

    private fun drawnWithMaps(mask: Mask) =
        photo.copyOf().also { pixels ->
            DetailMap(WIDTH, HEIGHT, Space.SRGB).use { detail ->
                // Some haze and some texture.
                val rough = ByteArray(photo.size) { if (it % 4 == 3) -1 else (90 + it / 4 * 37 % 60).toByte() }
                detail.add(rough, whole)
                MaskPlaces(WIDTH, HEIGHT).use { places ->
                    val masks = PhotoMasks(listOf(mask), places, null, null)
                    checkNotNull(Development.of("{}", Space.SRGB, null, detail, masks = masks)).use {
                        it.draw(pixels, whole)
                    }
                }
            }
        }

    @Test
    fun `a new mask lies in what the crop leaves and is dragged by its grips`() {
        val right = PLAIN.replace(ALL, """{"left":0.5,"top":0.0,"width":0.5,"height":1.0}""")
        val circle = newMask(MaskKind.CIRCLE, right, WIDTH, HEIGHT)
        assertNear(Place(0.75, 0.375), checkNotNull(circle.circle).centre)
        assertThrows(IllegalArgumentException::class.java) { newMask(MaskKind.BRUSH, right, WIDTH, HEIGHT) }

        val painted = circle.copy(strokes = listOf(stroke), inverted = true)
        val moved = painted.dragged(MaskGrip.WHOLE, Place(0.5, 0.25))
        assertEquals(painted.copy(circle = checkNotNull(circle.circle).copy(centre = Place(0.5, 0.25))), moved)
        assertNear(
            Place(0.3, 0.25),
            Place(checkNotNull(moved.dragged(MaskGrip.WIDTH, Place(0.8, 0.3)).circle).radii.x, 0.25),
        )
        assertEquals(90.0, checkNotNull(moved.dragged(MaskGrip.TOP, Place(0.9, 0.25)).circle).angle, 1e-9)
        assertEquals(-10.0, checkNotNull(moved.turned(-10.0).circle).angle, 1e-9)
        val gradient = newMask(MaskKind.GRADIENT, PLAIN, WIDTH, HEIGHT)
        assertEquals(Place(0.1, 0.1), gradient.dragged(MaskGrip.FROM, Place(0.1, 0.1)).gradient?.from)
        assertEquals("a circle has no ends", circle, circle.dragged(MaskGrip.TO, Place(0.1, 0.1)))
    }

    @Test
    fun `the outline of a mask is where the turned photo has it`() {
        val straight = checkNotNull(upper.outline(PLAIN, WIDTH, HEIGHT))
        assertEquals(listOf(MaskGrip.WHOLE, MaskGrip.FROM, MaskGrip.TO), straight.grips.map { it.first })
        assertNear(Place(0.0, 120.0), straight.grips[1].second)
        assertEquals(3 to 0, straight.lines.size to straight.edges.size)
        val (left, right) = straight.lines[1].toList().sortedBy { it.x }
        assertNear(Place(-700.0, 120.0), left)
        assertNear(Place(700.0, 120.0), right)

        val turned = """{"mirrored":false,"quarterTurns":1,"straighten":0.0,"crop":$ALL}"""
        val circle = checkNotNull(round.outline(turned, WIDTH, HEIGHT))
        assertNear(Place(150.0, 200.0), circle.grips[0].second)
        assertNear("the left side is at the top", Place(150.0, 120.0), circle.grips[1].second)
        assertEquals(listOf(72, 72), circle.edges.map { it.size })
        assertNear(Place(0.7, 0.375), round.edgeTowards(Place(0.6, 0.375)))
        assertNull(Mask(strokes = listOf(stroke)).outline(PLAIN, WIDTH, HEIGHT))
    }

    private fun assertNear(
        message: String,
        expected: Place,
        actual: Place,
    ) = assertTrue("$message: $actual", abs(expected.x - actual.x) < 1e-6 && abs(expected.y - actual.y) < 1e-6)

    /** The dark half of the photo, whose edge is softer in the map of the server. */
    private val half = Mask(subject = Subject(MAP))
    private val found = Cells(200, ByteArray(200 * 150) { if (it % 200 < 100) -1 else 0 })

    private fun edges(pixels: ByteArray = photo) =
        checkNotNull(SubjectEdges.of(found, WIDTH, HEIGHT)).also { it.add(pixels, whole) }

    @Test
    fun `a mask of the subject reaches to its edge in the photo, and that of the background from there on`() {
        edges().use { edges ->
            MaskPlaces(WIDTH, HEIGHT).use { places ->
                places.learn(MAP, edges)
                val area = places.area(half, 0, null, null, null)
                val (within, beyond) = area.at(199, 150) to area.at(200, 150)
                assertTrue("$within and $beyond", within > 240 && beyond < 15)
                val around = places.area(half.copy(inverted = true), 0, null, null, null)
                assertEquals(255 - within to 255 - beyond, around.at(199, 150) to around.at(200, 150))
                val darker = photo.copyOf()
                val masks = PhotoMasks(listOf(half.with(Setting.EXPOSURE, -1.0)), places, null, null)
                checkNotNull(Development.of("{}", Space.SRGB, null, null, masks = masks)).use { it.draw(darker, whole) }
                assertTrue(darker.at(190, 150) < 40)
                assertEquals(210, darker.at(210, 150))
            }
        }
    }

    @Test
    fun `a shader finds the mask of a subject from its texture and both ends of the coverage`() {
        // Hardly any colour and noise in it, where what a pixel is multiplied with gets large.
        val noisy =
            ByteArray(photo.size) {
                if (it % 4 == 3) -1 else (photo[it - it % 4] + it / 4 * 7919 % 5 + it % 4).toByte()
            }
        val mixed = half.copy(parts = listOf(MaskPart(subtracts = true, circle = round.circle)))
        edges(noisy).use { edges ->
            val texture = edges.texture()
            val numbers = ByteBuffer.wrap(texture.texels).order(ByteOrder.nativeOrder()).asShortBuffer()

            fun number(
                column: Int,
                row: Int,
                channel: Int,
            ) = halfOf(numbers[(row * texture.width + column) * 4 + channel])

            /** Between the middles of the cells, as a graphics chip has it. */
            fun numberAt(
                x: Int,
                y: Int,
                channel: Int,
            ): Float {
                val (left, across) = placeOf(x, WIDTH, texture.width)
                val (above, down) = placeOf(y, HEIGHT, texture.height)
                val (upper, lower) =
                    listOf(above, above + 1).map { row ->
                        val ends =
                            listOf(left, left + 1).map { number(it.coerceAtMost(texture.width - 1), row, channel) }
                        ends[0] + (ends[1] - ends[0]) * across
                    }
                return upper + (lower - upper) * down
            }
            MaskPlaces(WIDTH, HEIGHT).use { places ->
                places.learn(MAP, edges)
                val coverage = places.coverage(mixed)
                val with = checkNotNull(coverage.with)
                assertEquals("nothing of it, nothing of the mask", 0, coverage.without.bytes.count { it.toInt() != 0 })
                val area = places.area(mixed, 0, null, null, null)
                var most = 0f
                for (y in 5 until HEIGHT - 5 step 7) {
                    for (x in 0 until WIDTH) {
                        val roots = List(3) { sqrt(lightOf(noisy[(y * WIDTH + x) * 4 + it])) }
                        val sum =
                            roots.indices.sumOf { (roots[it] * numberAt(x, y, it)).toDouble() } + numberAt(x, y, 3)
                        val part = ((sum - 0.1) / 0.8).coerceIn(0.0, 1.0)
                        val none = coverage.without.at(x, y)
                        val shown = none + part * (with.at(x, y) - none)
                        most = maxOf(most, abs(shown - area.at(x, y)).toFloat())
                    }
                }
                assertTrue("$most", most <= 1.5f)
            }
        }
    }

    /** The cell before a pixel, and how far it is from there to the next one. */
    private fun placeOf(
        pixel: Int,
        pixels: Int,
        cells: Int,
    ): Pair<Int, Float> {
        val place = ((pixel + 0.5f) / pixels * cells - 0.5f).coerceIn(0f, cells - 1f)
        val before = place.toInt().coerceAtMost(cells - 2)
        return before to place - before
    }

    private fun halfOf(bits: Short): Float {
        val number = bits.toInt()
        val (exponent, rest) = (number shr 10 and 0x1f) to (number and 0x3ff) / 1024f
        val size = if (exponent == 0) rest * 2f.pow(-14) else (1 + rest) * 2f.pow(exponent - 15)
        return if (number < 0) -size else size
    }

    private fun lightOf(code: Byte): Float {
        val value = (code.toInt() and 0xff) / 255f
        return if (value <= 0.04045f) value / 12.92f else ((value + 0.055f) / 1.055f).pow(2.4f)
    }

    @Test
    fun `without its subject a mask is not drawn at all`() {
        assertThrows(RuntimeException::class.java) { drawn(listOf(half.with(Setting.EXPOSURE, -1.0))) }
        MaskPlaces(WIDTH, HEIGHT).use { places ->
            assertThrows(RuntimeException::class.java) { places.area(half, 0, null, null, null) }
            assertThrows(RuntimeException::class.java) { places.coverage(half) }
        }
        assertNull("no map has as many", SubjectEdges.of(Cells(2000, ByteArray(2000)), WIDTH, HEIGHT))
        assertNull("nor rows that are not full", SubjectEdges.of(Cells(40, ByteArray(50)), WIDTH, HEIGHT))
    }

    @Test
    fun `each mask is of its own subject, and needs that one`() {
        val above = Cells(200, ByteArray(200 * 150) { if (it < 200 * 75) -1 else 0 })
        val sky = Mask(subject = Subject(SKY, SubjectKind.SKY))
        checkNotNull(SubjectEdges.of(above, WIDTH, HEIGHT)).use { ofSky ->
            ofSky.add(photo, whole)
            edges().use { edges ->
                MaskPlaces(WIDTH, HEIGHT).use { places ->
                    places.learn(MAP, edges)
                    assertThrows(RuntimeException::class.java) { places.area(sky, 0, null, null, null) }
                    places.learn(SKY, ofSky)
                    val (left, top) = listOf(half, sky).map { places.area(it, 0, null, null, null) }
                    val corners = listOf(50 to 50, 350 to 50, 50 to 250, 350 to 250)
                    assertEquals(listOf(255, 0, 255, 0), corners.map { (x, y) -> left.at(x, y) })
                    assertEquals(listOf(255, 255, 0, 0), corners.map { (x, y) -> top.at(x, y) })
                    places.forget(SKY)
                    assertThrows(RuntimeException::class.java) { places.area(sky, 0, null, null, null) }
                    assertArrayEquals(left.bytes, places.area(half, 0, null, null, null).bytes)
                }
                val (first, second) = edges.texture() to ofSky.texture()
                val both = first.over(listOf(second))
                assertEquals(first.width to first.height + second.height, both.width to both.height)
                assertArrayEquals(first.texels + second.texels, both.texels)
            }
        }
    }

    @Test
    fun `a tile needs the subject of its masks`() {
        val pixels = Pixels(WIDTH, HEIGHT, photo)
        val stage = Stage(PLAIN, Colour.PLAIN.text, listOf(half.with(Setting.EXPOSURE, -3.0)), isKnown = true)
        elea.engine.Subject(pixels, pixels).use { subject ->
            assertThrows(RuntimeException::class.java) { subject.tile(stage, 8, null) }
            assertFalse(subject.learn(MAP, Cells(40, ByteArray(0))))
            assertTrue(subject.learn(MAP, found))
            val tile = subject.tile(stage, 8, null).bytes.map { it.toInt() and 0xff }
            assertTrue("$tile", tile[0] < 20)
            assertEquals(210, tile[7 * 4])
        }
    }

    @Test
    fun `the history tells of the subject and of its background`() {
        val background = half.copy(inverted = true)
        val stages =
            listOf(
                emptyList(),
                listOf(half),
                listOf(half, background),
                listOf(half, background.copy(parts = listOf(MaskPart(subtracts = true, subject = Subject(MAP))))),
            ).map { Stage(PLAIN, Colour.PLAIN.text, it, isKnown = true) }
        val second = MaskName(MaskKind.BACKGROUND, 1)
        assertEquals(
            listOf(
                Phrase.MaskAdded(MaskName(MaskKind.SUBJECT, 1)),
                Phrase.MaskAdded(second),
                Phrase.ShapeAdded(second, Joining.SUBTRACT, MaskKind.SUBJECT),
            ),
            Stage.words(stages, WIDTH, HEIGHT).drop(1).map { it.phrases.single() },
        )
        assertEquals(second, stages[2].masks.nameOf(1))
        assertThrows(IllegalArgumentException::class.java) { newMask(MaskKind.SUBJECT, PLAIN, WIDTH, HEIGHT) }
        assertNull("nothing to take hold of", half.outline(PLAIN, WIDTH, HEIGHT))
    }

    @Test
    fun `the history tells of the sky and of everything but it`() {
        val sky = Mask(subject = Subject(SKY, SubjectKind.SKY))
        val stages =
            listOf(emptyList(), listOf(half), listOf(half, sky), listOf(half, sky, sky.copy(inverted = true)))
                .map { Stage(PLAIN, Colour.PLAIN.text, it, isKnown = true) }
        assertEquals(
            listOf(MaskKind.SUBJECT, MaskKind.SKY, MaskKind.AROUND_SKY).map { Phrase.MaskAdded(MaskName(it, 1)) },
            Stage.words(stages, WIDTH, HEIGHT).drop(1).map { it.phrases.single() },
        )
    }

    @Test
    fun `the history tells of persons by the number of each`() {
        val (ann, ben) = listOf(MAP, SKY).map { Mask(subject = Subject(it, SubjectKind.PERSON)) }
        val stages =
            listOf(emptyList(), listOf(ann), listOf(ann, ben), listOf(ann, ben, ben.copy(inverted = true)))
                .map { Stage(PLAIN, Colour.PLAIN.text, it, isKnown = true) }
        assertEquals(
            listOf(MaskKind.PERSON to 1, MaskKind.PERSON to 2, MaskKind.AROUND_PERSON to 2)
                .map { (kind, number) -> Phrase.MaskAdded(MaskName(kind, number)) },
            Stage.words(stages, WIDTH, HEIGHT).drop(1).map { it.phrases.single() },
        )
    }

    @Test
    fun `the history tells of everyone apart from persons`() {
        val everyone = Mask(subject = Subject(MAP, SubjectKind.EVERYONE))
        val stages =
            listOf(emptyList(), listOf(everyone), listOf(everyone, everyone.copy(inverted = true)))
                .map { Stage(PLAIN, Colour.PLAIN.text, it, isKnown = true) }
        assertEquals(
            listOf(MaskKind.EVERYONE, MaskKind.AROUND_EVERYONE).map { Phrase.MaskAdded(MaskName(it, 1)) },
            Stage.words(stages, WIDTH, HEIGHT).drop(1).map { it.phrases.single() },
        )
    }

    @Test
    fun `the history tells of an improvement instead of its masks`() {
        fun brighter(
            exposure: Double,
            kind: SubjectKind,
        ) = Mask(
            subject = Subject(MAP, kind),
            adjustments = mapOf("exposure" to exposure, "shadows" to exposure * 20, "saturation" to exposure * 8),
        )
        val stages =
            listOf(
                listOf(round),
                listOf(round, brighter(0.5, SubjectKind.EVERYONE)),
                listOf(round, brighter(1.0, SubjectKind.PERSON)),
                listOf(round, brighter(1.0, SubjectKind.PERSON).with(Setting.SATURATION, 9.0)),
                listOf(round, brighter(1.0, SubjectKind.PERSON)),
                listOf(round),
            ).map { Stage(PLAIN, Colour.PLAIN.text, it, isKnown = true) }
        val grey = Mask(subject = Subject(MAP), inverted = true, adjustments = mapOf("saturation" to -100.0))
        val around = Stage(PLAIN, Colour.PLAIN.text, listOf(round, grey), isKnown = true)
        assertEquals(
            listOf(
                Phrase.Improved(MaskKind.EVERYONE, Improvement.BRIGHTER, 50),
                Phrase.Improved(MaskKind.PERSON, Improvement.BRIGHTER, 100),
                Phrase.MaskAmount(MaskName(MaskKind.PERSON, 1), Setting.SATURATION.ordinal, 9.0),
                Phrase.MaskAmount(MaskName(MaskKind.PERSON, 1), Setting.SATURATION.ordinal, 8.0),
                Phrase.ImprovementRemoved(MaskKind.PERSON, Improvement.BRIGHTER),
                Phrase.Improved(MaskKind.SUBJECT, Improvement.GREY_AROUND, 100),
            ),
            Stage.words(stages + around, WIDTH, HEIGHT).drop(1).map { it.phrases.single() },
        )
    }

    @Test
    fun `a brush paints finer where the photo is larger, and only as long as there is room`() {
        val brush = Brush(size = 50.0, softness = 30.0, erases = true)
        assertTrue(brush.radiusOn(4000.0) < brush.radiusOn(1000.0))
        val path = List(50) { Place(0.1 + it * 0.01, 0.2) }
        assertEquals(
            BrushStroke(0.05, 30.0, erases = true, listOf(path.first(), path.last())),
            brush.strokeAlong(path, 0.05, most = 100)?.let {
                it.copy(points = it.points.map { at -> Place(at.x, 0.2) })
            },
        )
        assertNull(brush.strokeAlong(emptyList(), 0.05, most = 100))
        assertNull(brush.strokeAlong(path, 0.05, most = 0))
        val masks = listOf(round, Mask(strokes = List(100) { stroke }))
        assertEquals(listOf(2800, 0, 2800), List(3) { Brush.roomIn(masks, it, 0) })
        assertEquals("in the next shape", 2800, Brush.roomIn(masks, 1, 1))
    }

    @Test
    fun `the history tells of the shapes of a mask`() {
        val taken = MaskPart(subtracts = true, circle = round.circle)
        val within = MaskPart(subtracts = true, inverted = true, strokes = listOf(stroke))
        val stages =
            listOf(
                round,
                round.copy(parts = listOf(taken)),
                round.copy(parts = listOf(taken, within)),
                round.copy(parts = listOf(within)),
            ).map { Stage(PLAIN, Colour.PLAIN.text, listOf(it), isKnown = true) }
        val name = MaskName(MaskKind.CIRCLE, 1)
        assertEquals(
            listOf(
                Phrase.ShapeAdded(name, Joining.SUBTRACT, MaskKind.CIRCLE),
                Phrase.ShapeAdded(name, Joining.WITHIN, MaskKind.BRUSH),
                Phrase.ShapeRemoved(name, MaskKind.CIRCLE),
            ),
            Stage.words(stages, WIDTH, HEIGHT).drop(1).map { it.phrases.single() },
        )
    }

    @Test
    fun `the history tells what became of the masks and keeps them`() {
        val stages =
            listOf(
                emptyList(),
                listOf(round),
                listOf(round, round.copy(inverted = true)),
                listOf(round, round.copy(inverted = true).with(Setting.TINT, 12.0)),
                listOf(round, round.with(Setting.TINT, 12.0)),
                listOf(round.with(Setting.TINT, 12.0)),
            ).map { Stage(PLAIN, Colour.PLAIN.text, it, isKnown = true) }
        val second = MaskName(MaskKind.CIRCLE, 2)
        assertEquals(
            listOf(
                Phrase.MaskAdded(MaskName(MaskKind.CIRCLE, 1)),
                Phrase.MaskAdded(second),
                Phrase.MaskAmount(second, Setting.TINT.ordinal, 12.0),
                Phrase.MaskChanged(second),
                Phrase.MaskRemoved(MaskName(MaskKind.CIRCLE, 1)),
            ),
            Stage.words(stages, WIDTH, HEIGHT).drop(1).map { it.phrases.single() },
        )
        assertFalse(stages[1].isSame(stages[0]))
        assertEquals(second, stages[2].masks.nameOf(1))

        val steps = Stage.steps(stages.take(2), at = 1)
        assertTrue(steps, """"masks":[{"circle":""" in steps)
        val removed = Stage.steps(listOf(stages[1], stages[0]), at = 1)
        assertTrue("that there are none is said", """"masks":[]""" in removed)
        assertNotEquals(stages[1], stages[2])
    }

    @Test
    fun `a saved edit with masks is known, but not one with masks of a later version`() {
        fun entry(mask: String) =
            """{"id":1,"action":"edited","style":null,"createdAt":"2026-05-01T10:00:01Z","edit":
                {"mirrored":false,"quarterTurns":0,"straighten":0,"crop":$ALL,"masks":[$mask]}}"""
        val circle = """"circle":{"centre":[0.5,0.375],"radii":[0.2,0.1],"feather":50}"""
        val subject = """"subject":{"map":"$MAP"}"""
        val sharp = """"subject":{"map":"$MAP","sharp":true}"""
        val sky = """"subject":{"map":"$SKY","kind":"sky"}"""
        val known = listOf(subject, sky).map { """{$circle,"parts":[{$it}]}""" } + "{$circle}"
        val later = listOf("""{$circle,"sky":true}""", """{$circle,"parts":[{$sharp}]}""")
        for ((mask, isKnown) in known.map { it to true } + later.map { it to false }) {
            History("""{"entries":[${entry(mask)}],"later":0}""", WIDTH, HEIGHT).use {
                assertEquals(mask, isKnown, it.versions.last().isKnown)
                val stage = it.stage(it.versions.lastIndex)
                assertEquals(round, stage.masks.single().copy(parts = emptyList()))
            }
        }
    }
}
