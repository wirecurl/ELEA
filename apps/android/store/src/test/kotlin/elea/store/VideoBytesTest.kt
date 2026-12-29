package elea.store

import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import okio.Buffer
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Test
import java.io.IOException
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import kotlin.concurrent.thread

class VideoBytesTest {
    private val film = ByteArray(700_000) { (it % 251).toByte() }
    private val asked = CopyOnWriteArrayList<RecordedRequest>()
    private var answer: (RecordedRequest) -> MockResponse = ::part
    private val server = MockWebServer()

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    asked += request
                    return answer(request)
                }
            }
        server.start()
    }

    @After
    fun stop() = server.close()

    private fun part(request: RecordedRequest): MockResponse {
        val (from, to) = checkNotNull(request.headers["Range"]).removePrefix("bytes=").split('-').map(String::toInt)
        val last = minOf(to, film.lastIndex)
        return MockResponse
            .Builder()
            .code(206)
            .addHeader("Content-Range", "bytes $from-$last/${film.size}")
            .addHeader("ETag", "\"a\"")
            .body(Buffer().write(film, from, last - from + 1))
            .build()
    }

    private fun answer(
        code: Int,
        vararg headers: Pair<String, String>,
    ) = MockResponse
        .Builder()
        .code(code)
        .apply { headers.forEach { (name, value) -> addHeader(name, value) } }
        .build()

    private fun bytes() = VideoBytes(OkHttpClient(), VideoFile(server.url("/light"), server.url("/best")))

    /** All from [position] on, up to [count]. */
    private fun VideoBytes.take(
        position: Int,
        count: Int,
    ): ByteArray {
        val into = ByteArray(count + 1)
        var got = 0
        while (got < count) {
            val more = read(position.toLong() + got, into, got + 1, count - got)
            if (more < 0) break
            got += more
        }
        return into.copyOfRange(1, got + 1)
    }

    @Test
    fun `gives any part of the file, and asks for each block once`() {
        val bytes = bytes()
        assertEquals(700_000L, bytes.size())
        assertArrayEquals(film.copyOfRange(690_000, 700_000), bytes.take(690_000, 20_000))
        assertArrayEquals("over the edge of a block", film.copyOfRange(262_000, 263_000), bytes.take(262_000, 1_000))
        assertArrayEquals(film.copyOfRange(0, 10), bytes.take(0, 10))
        assertEquals(-1, bytes.read(700_000, ByteArray(1), 0, 1))
        assertEquals(3, asked.size)
        assertEquals("all of the same file", listOf(null, "\"a\"", "\"a\""), asked.map { it.headers["If-Match"] })
        assertEquals(setOf("/light"), asked.map { it.url.encodedPath }.toSet())
    }

    @Test
    fun `waits for a video the server is still making, until nobody wants it any more`() {
        var isMade = false
        answer = { if (isMade) part(it) else answer(202, "Retry-After" to "1").also { isMade = true } }
        assertEquals(700_000L, bytes().size())

        val begun = CountDownLatch(1)
        answer = {
            begun.countDown()
            answer(202, "Retry-After" to "30")
        }
        val given = bytes()
        thread {
            begun.await()
            given.close()
        }
        val started = System.nanoTime()
        assertThrows(IOException::class.java) { given.size() }
        assertEquals("at once", 0, (System.nanoTime() - started) / 10_000_000_000)
        assertThrows("for good", IOException::class.java) { given.size() }
    }

    @Test
    fun `fails when the server does not send what was asked for`() {
        val empty = answer(206, "Content-Range" to "bytes 0-9/700")
        for (failure in listOf(answer(404), answer(200), answer(206), empty)) {
            answer = { failure }
            assertThrows(IOException::class.java) { bytes().take(0, 10) }
        }
    }
}
