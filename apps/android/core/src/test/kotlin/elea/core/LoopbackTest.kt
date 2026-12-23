package elea.core

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException
import java.net.InetAddress
import java.net.Socket
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

class LoopbackTest {
    private val pages =
        BrowserPages("You can close this tab.", "Not <this> one.", BrowserPages.Link("Back & on", "intent:#a\"b"))
    private val browser = OkHttpClient()

    private suspend fun get(
        url: String,
        method: String = "GET",
    ): Pair<Int, String> =
        withContext(Dispatchers.IO) {
            val body = if (method == "POST") ByteArray(0).toRequestBody() else null
            browser
                .newCall(
                    Request
                        .Builder()
                        .url(url)
                        .method(method, body)
                        .build(),
                ).execute()
                .use { it.code to it.body.string() }
        }

    @Test
    fun `the challenge is the S256 of the verifier`() {
        // The example of RFC 7636, appendix B.
        assertEquals(
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM",
            Pkce.challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
        )
        assertNotEquals(Pkce.secret(), Pkce.secret())
        assertTrue(Pkce.secret().matches(Regex("[A-Za-z0-9_-]{43}")))
    }

    @Test
    fun `takes the code that comes with its state, then closes the port`() =
        runBlocking {
            Loopback.bind().use { loopback ->
                assertTrue(loopback.redirectUri.matches(Regex("http://127\\.0\\.0\\.1:[1-9][0-9]*/callback")))
                val waiting = async { loopback.await("the-state", pages) }

                val (status, page) = get("${loopback.redirectUri}?code=the%2Dcode&state=the-state")

                assertEquals(200, status)
                assertTrue(page, "<p>You can close this tab.</p>" in page)
                assertTrue(page, "<a href=\"intent:#a&quot;b\">Back &amp; on</a>" in page)
                assertEquals("the-code", withTimeout(5.seconds) { waiting.await() })
                assertThrows(IOException::class.java) { runBlocking { get(loopback.redirectUri) } }
            }
            Unit
        }

    @Test
    fun `refuses everything else and keeps waiting`() =
        runBlocking {
            Loopback.bind().use { loopback ->
                val waiting = async { loopback.await("s", pages) }
                val origin = loopback.redirectUri.removeSuffix("/callback")

                listOf(
                    "/callback?state=other&code=stolen",
                    "/callback?code=stolen",
                    "/callback?state=s",
                    "/callback?state=s&code=",
                    "/callback?state=s&code=c&error=access_denied",
                    "/callback/more?state=s&code=c",
                    "/favicon.ico",
                    "/",
                ).forEach {
                    val (status, page) = get(origin + it)
                    assertEquals(it, 404, status)
                    assertTrue(page, "Not &lt;this&gt; one." in page)
                    assertFalse(page, "<a" in page)
                }
                assertEquals(404, get("${loopback.redirectUri}?state=s&code=c", "POST").first)
                assertFalse(waiting.isCompleted)
                get("${loopback.redirectUri}?state=s&code=right")

                assertEquals("right", withTimeout(5.seconds) { waiting.await() })
            }
        }

    @Test
    fun `an error from the server is a cancelled sign-in`() =
        runBlocking {
            Loopback.bind().use { loopback ->
                val waiting = async { loopback.await("s", pages) }

                assertEquals(200, get("${loopback.redirectUri}?error=access_denied&state=s").first)

                assertNull(withTimeout(5.seconds) { waiting.await() })
            }
        }

    @Test
    fun `connections that say nothing or nonsense do not stop the answer`() =
        runBlocking {
            Loopback.bind().use { loopback ->
                val waiting = async { loopback.await("s", pages) }
                val idle = withContext(Dispatchers.IO) { List(5) { connect(loopback) } }
                withContext(Dispatchers.IO) {
                    connect(loopback).use { it.getOutputStream().write("\u0000\r\n\r\n".encodeToByteArray()) }
                    connect(loopback).use { it.getOutputStream().write(ByteArray(100_000) { 'a'.code.toByte() }) }
                }

                get("${loopback.redirectUri}?state=s&code=c")

                assertEquals("c", withTimeout(5.seconds) { waiting.await() })
                idle.forEach(Socket::close)
            }
        }

    @Test
    fun `cancelling ends the wait and closes the port`() =
        runBlocking {
            Loopback.bind().use { loopback ->
                val started = CompletableDeferred<Unit>()
                val waiting =
                    async {
                        started.complete(Unit)
                        loopback.await("s", pages)
                    }
                started.await()
                val idle = withContext(Dispatchers.IO) { connect(loopback) }

                withTimeout(5.seconds) { waiting.cancelAndJoin() }

                assertThrows(IOException::class.java) { connect(loopback) }
                idle.close()
            }
        }

    @Test
    fun `running out of time is no broken port`() =
        runBlocking(Dispatchers.Default) {
            // Another thread than the one that ends the wait closes the port. Several at once let either be first; each
            // blocks a thread of Dispatchers.IO, which has 64.
            repeat(20) {
                launch {
                    repeat(50) {
                        Loopback.bind().use { assertNull(withTimeoutOrNull(1.milliseconds) { it.await("s", pages) }) }
                    }
                }
            }
        }

    @Test
    fun `listens again on the port it had`() =
        runBlocking {
            val port = Loopback.bind().use { it.port }

            Loopback.bind(port).use { assertEquals(port, it.port) }
        }

    private fun connect(loopback: Loopback) = Socket(InetAddress.getByName("127.0.0.1"), loopback.port)
}
