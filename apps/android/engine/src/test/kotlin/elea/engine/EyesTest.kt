package elea.engine

import elea.core.Place
import elea.core.RedEye
import elea.core.Retouch
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs
import kotlin.math.hypot

private const val WIDTH = 400
private const val HEIGHT = 300

class EyesTest {
    /** Skin with an eye around the middle, whose pupil is red and has this [radius] in pixels. */
    private fun face(radius: Double): ByteArray {
        val colours = listOf(listOf(190, 40, 45), listOf(70, 105, 135), listOf(205, 155, 130))
        return ByteArray(WIDTH * HEIGHT * 4) {
            val (x, y) = it / 4 % WIDTH + 0.5 to it / 4 / WIDTH + 0.5
            val off = hypot(x - 200, y - 150) / radius
            val colour = colours[off.toInt().coerceAtMost(2)]
            (if (it % 4 == 3) 255 else colour[it % 4]).toByte()
        }
    }

    private fun ByteArray.cut(part: Part): ByteArray =
        ByteArray(part.width * part.height * 4) {
            val (x, y) = it / 4 % part.width + part.left to it / 4 / part.width + part.top
            this[(y * WIDTH + x) * 4 + it % 4]
        }

    private fun ByteArray.at(
        x: Int,
        y: Int,
    ) = List(3) { this[(y * WIDTH + x) * 4 + it].toInt() and 0xff }

    private fun search(
        photo: ByteArray,
        search: EyeSearch,
    ): EyeFound {
        val part = search.area(WIDTH, HEIGHT)
        if (search.unsure > 0) assertTrue("no more of a file than it takes: $part", part.width < WIDTH / 2)
        return search.run(photo.cut(part), part, WIDTH, HEIGHT)
    }

    private val inMiddle = EyeSearch(Place(0.505, 0.38), reach = 0.02)

    private fun ByteArray.drawn(
        retouch: Retouch,
        before: Retouch? = null,
        onto: ByteArray = this,
        within: Part = Part(0, 0, WIDTH, HEIGHT),
    ): ByteArray {
        val picture = onto.copyOf()

        fun lay(
            part: Part,
            pixels: ByteArray,
        ) = repeat(part.height) { row ->
            val from = row * part.width * 4
            pixels.copyInto(picture, ((part.top + row) * WIDTH + part.left) * 4, from, from + part.width * 4)
        }
        checkNotNull(Retouching.of(retouch, WIDTH, HEIGHT, within, before)).use { retouching ->
            retouching.needs.forEach { retouching.tell(it, cut(it)) }
            retouching.areas.forEach { lay(it, cut(it)) }
            retouching.draw(::lay)
        }
        return picture
    }

    @Test
    fun `a large pupil is found for sure in the preview`() {
        val (eye, isSure) = search(face(9.0), inMiddle)
        assertTrue(isSure)
        checkNotNull(eye)
        assertTrue("$eye", abs(eye.at.x - 0.5) < 0.003 && abs(eye.at.y - 0.375) < 0.003)
        assertTrue("$eye", eye.radius * WIDTH in 8.0..12.0)
        assertTrue(listOf(eye).areEyes(WIDTH, HEIGHT))
    }

    @Test
    fun `for a small one and where there is none, the file has to tell`() {
        assertFalse(search(face(3.0), inMiddle).isSure)
        val nowhere = inMiddle.copy(at = Place(0.2, 0.2))
        assertEquals(EyeFound(null, isSure = false), search(face(9.0), nowhere))
        assertEquals(EyeFound(null, isSure = true), search(face(9.0), nowhere.copy(unsure = 800)))
    }

    @Test
    fun `a pupil gets dark and nothing else changes`() {
        val photo = face(9.0)
        val eye = checkNotNull(search(photo, inMiddle).eye)
        val picture = photo.drawn(Retouch(eyes = listOf(eye)))
        assertTrue("${picture.at(200, 150)}", picture.at(200, 150).all { it < 50 })
        for ((x, y) in listOf(212 to 150, 200 to 120, 20 to 20)) assertEquals(photo.at(x, y), picture.at(x, y))
        val near = Part(200, 140, 260, 160)
        val half = photo.drawn(Retouch(eyes = listOf(eye)), within = near)
        assertEquals("what is drawn of a part is the same", picture.at(203, 151), half.at(203, 151))
        assertEquals("and nothing beside it", photo.at(197, 151), half.at(197, 151))
    }

    @Test
    fun `one after the other they look as if all were drawn at once`() {
        val photo = face(9.0)
        val eye = checkNotNull(search(photo, inMiddle).eye)
        val beside = eye.copy(at = Place(eye.at.x + 0.01, eye.at.y), least = 0.5)
        // It shows the pupil and hides a part of it.
        val spot =
            RetouchSpot(
                0.01,
                copies = true,
                pieces = listOf(RetouchPiece(listOf(Place(0.52, 0.375)), Place(-0.02, 0.0))),
            )
        val states =
            listOf(
                Retouch.NONE,
                Retouch(eyes = listOf(eye)),
                Retouch(eyes = listOf(eye, beside)),
                Retouch(listOf(spot), listOf(beside)),
                Retouch(listOf(spot), listOf(beside, eye)),
            )
        for (before in states) {
            for (after in states) {
                val anew = photo.drawn(after)
                assertArrayEquals("$before $after", anew, photo.drawn(after, before, onto = photo.drawn(before)))
            }
        }
    }

    @Test
    fun `what is no eye of the photo is refused`() {
        val low = RedEye(Place(0.5, 0.8), radius = 0.01, least = 1.5)
        assertFalse(listOf(low).areEyes(WIDTH, HEIGHT))
        assertNull(Retouching.of(Retouch(eyes = listOf(low)), WIDTH, HEIGHT))
        assertFalse(List(101) { low.copy(at = Place(0.5, 0.3)) }.areEyes(WIDTH, HEIGHT))
        val part = inMiddle.area(WIDTH, HEIGHT)
        assertThrows("too few pixels", RuntimeException::class.java) { inMiddle.run(ByteArray(8), part, WIDTH, HEIGHT) }
        val small = part.copy(right = part.left + 4)
        assertThrows("not all of them", RuntimeException::class.java) {
            inMiddle.run(face(9.0).cut(small), small, WIDTH, HEIGHT)
        }
    }
}
