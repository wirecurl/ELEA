package elea.android.ui.photos

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.abs

/** Against what the reference implementation, which the web app uses, makes of the same images. */
class ThumbhashTest {
    private fun hash(hex: String) = hex.hexToByteArray()

    private fun near(
        expected: List<Int>,
        colour: Int,
        tolerance: Int,
    ) {
        val actual = listOf(16, 8, 0).map { colour shr it and 0xFF }
        assertTrue("$expected, was $actual", expected.zip(actual).all { (a, b) -> abs(a - b) <= tolerance })
        assertEquals(0xFF, colour ushr 24)
    }

    /** The mean colour of a quarter of the image. */
    private fun Pixels.quarter(
        right: Boolean,
        below: Boolean,
    ): Int {
        val columns = if (right) width / 2 until width else 0 until width / 2
        val rows = if (below) height / 2 until height else 0 until height / 2
        val pixels = rows.flatMap { y -> columns.map { x -> argb[y * width + x] } }
        return listOf(24, 16, 8, 0).sumOf { shift -> pixels.map { it ushr shift and 0xFF }.average().toInt() shl shift }
    }

    private fun check(
        hex: String,
        size: Pair<Int, Int>,
        average: List<Int>,
        quarters: List<List<Int>>,
    ) {
        near(average, checkNotNull(thumbhashColour(hash(hex))), tolerance = 1)
        val pixels = checkNotNull(decodeThumbhash(hash(hex)))
        assertEquals(size, pixels.width to pixels.height)
        near(quarters[0], pixels.quarter(right = false, below = false), tolerance = 8)
        near(quarters[1], pixels.quarter(right = true, below = false), tolerance = 8)
        near(quarters[2], pixels.quarter(right = false, below = true), tolerance = 8)
        near(quarters[3], pixels.quarter(right = true, below = true), tolerance = 8)
    }

    @Test
    fun landscape() =
        check(
            "1b090e6d9a807887658877888868788778a007f887",
            16 to 11,
            listOf(123, 119, 85),
            listOf(listOf(55, 53, 81), listOf(203, 35, 189), listOf(46, 202, 19), listOf(189, 185, 59)),
        )

    @Test
    fun portrait() =
        check(
            "1bf90d6d1a807865888788687888888778a008f778",
            11 to 16,
            listOf(119, 123, 85),
            listOf(listOf(53, 57, 78), listOf(191, 37, 182), listOf(38, 208, 17), listOf(185, 188, 54)),
        )

    @Test
    fun `one with transparency has its waves elsewhere`() =
        check(
            "1e398a65143cd08b659977587978b027fb8610638888888878",
            16 to 16,
            listOf(148, 119, 97),
            listOf(listOf(102, 66, 96), listOf(196, 52, 191), listOf(100, 175, 42), listOf(190, 188, 58)),
        )

    @Test
    fun `what is no thumbhash decodes to nothing`() {
        val whole = hash("1b090e6d9a807887658877888868788778a007f887")
        for (size in 0 until whole.size) assertNull("$size bytes", decodeThumbhash(whole.copyOf(size)))
        assertNull(thumbhashColour(ByteArray(4)))
        assertNull(decodeThumbhash(ByteArray(25)))
        assertNotNull(decodeThumbhash(ByteArray(25) { 0xFF.toByte() }))
    }
}
