package elea.engine

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test

/** Exported only for this test, by a build of `crates/android` for tests. */
internal object Panics {
    @JvmStatic
    external fun panic()
}

class EngineTest {
    private val photo = pixels(200, 60, 40, 255, 20, 90, 160, 255)

    private fun pixels(vararg channels: Int) = ByteArray(channels.size) { channels[it].toByte() }

    private fun developed(
        adjustments: String,
        space: Space = Space.SRGB,
    ) = photo.copyOf().also { assertTrue(Engine.develop(it, width = 2, height = 1, space, adjustments)) }

    @Test
    fun `light and colour change in place`() {
        assertArrayEquals(photo, developed("{}"))
        val grey = developed("""{"saturation": -100}""").map { it.toInt() and 0xff }
        for (pixel in grey.chunked(4)) {
            assertEquals("$grey", 1, pixel.take(3).distinct().size)
            assertEquals(255, pixel[3])
        }
        val evened = developed("""{"evenLight": 80, "exposure": 0.5}""")
        assertFalse(evened.contentEquals(developed("""{"exposure": 0.5}""")))
    }

    @Test
    fun `the numbers of a picture mean what its space says`() {
        val warm = """{"temperature": 40}"""
        assertFalse(developed(warm).contentEquals(developed(warm, Space.DISPLAY_P3)))
        assertArrayEquals(photo, developed("{}", Space.DISPLAY_P3))
    }

    @Test
    fun `what a later version wrote is ignored, but without its look or in another form the photo stays`() {
        assertArrayEquals(developed("""{"contrast": 20}"""), developed("""{"contrast": 20, "haze": {"amount": 5}}"""))
        val table = "a".repeat(64)
        for (unknown in listOf(
            """{"exposure": 1, "look": {"name": "later", "strength": 100}}""",
            """{"exposure": 1, "look": {"name": "Film", "lut": "$table", "strength": 100}}""",
            """{"exposure": "bright"}""",
        )) {
            val pixels = photo.copyOf()
            assertFalse(unknown, Engine.develop(pixels, width = 2, height = 1, Space.SRGB, unknown))
            assertArrayEquals(photo, pixels)
        }
    }

    @Test
    fun `pixels that are no such picture are refused`() {
        for ((width, height) in listOf(3 to 1, -1 to 1)) {
            assertThrows(RuntimeException::class.java) {
                Engine.develop(photo.copyOf(), width, height, Space.SRGB, """{"exposure": 1}""")
            }
        }
    }

    @Test
    fun `a panic arrives as an exception and the app goes on`() {
        developed("{}")
        val panic = assertThrows(RuntimeException::class.java) { Panics.panic() }
        assertTrue(panic.message.orEmpty(), panic.message.orEmpty().contains("on purpose"))
        assertArrayEquals(photo, developed("{}"))
    }
}
