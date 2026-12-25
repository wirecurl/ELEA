package elea.store

import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrl
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

class VideoFileTest {
    private val light = "https://elea.test/light".toHttpUrl()
    private val best = "https://elea.test/best".toHttpUrl()

    /** What the server answers at each address, the last one from then on. */
    private val answers = mutableMapOf<HttpUrl, List<VideoAnswer>>()
    private val asked = mutableListOf<Pair<HttpUrl, String?>>()
    private val pauses = mutableListOf<Duration>()
    private var preparing = 0

    private fun VideoFile.open(): Int =
        open({ preparing += 1 }, pauses::add) { address, etag ->
            asked += address to etag
            val left = answers.getValue(address)
            answers[address] = left.drop(1).ifEmpty { left }
            left.first()
        }.status

    private fun there(etag: String) = listOf(VideoAnswer(206, etag, null))

    private fun making(after: String? = null) = VideoAnswer(202, null, after)

    @Test
    fun `a player gets the light version to the end`() {
        answers += mapOf(light to there("l"), best to there("o"))
        val file = VideoFile(light, best)
        assertFalse(file.isLight)
        repeat(2) { assertEquals(206, file.open()) }
        assertEquals(listOf(light to null, light to "l"), asked)
        assertTrue(file.isLight)
        answers[light] = listOf(VideoAnswer(412, null, null))
        assertEquals("another file is no better than none", 412, file.open())
        assertEquals(light to "l", asked.last())
    }

    @Test
    fun `a player stays with the original when the light version comes later`() {
        // Being made, impossible to make, no room for it, and a server that knows of none.
        for (status in listOf(202, 404, 507, 400)) {
            asked.clear()
            answers += mapOf(light to listOf(VideoAnswer(status, null, null)) + there("l"), best to there("o"))
            val file = VideoFile(light, best)
            repeat(2) { assertEquals(206, file.open()) }
            assertEquals(listOf(light to null, best to null, best to "o"), asked)
            assertFalse(file.isLight)
        }
        assertEquals(0, preparing)
    }

    @Test
    fun `a player waits for the light version when it decodes nothing else`() {
        answers += mapOf(light to listOf(making(), making()) + there("l"), best to listOf(making("3"), making("99")))
        val file = VideoFile(light, best)
        assertEquals(206, file.open())
        assertEquals(listOf(3.seconds, 30.seconds), pauses)
        assertEquals(2, preparing)
        assertTrue(file.isLight)
    }

    @Test
    fun `the original alone is asked for when it is wanted`() {
        answers += mapOf(best to listOf(VideoAnswer(404, null, null)) + there("o"))
        val file = VideoFile(null, best)
        assertEquals(404, file.open())
        assertEquals(206, file.open())
        assertEquals(listOf(best to null, best to null), asked)
        assertFalse(file.isLight)
    }
}
