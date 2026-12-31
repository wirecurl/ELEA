package elea.core

import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.Serializable
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import mockwebserver3.SocketEffect
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.Request
import okio.Buffer
import okio.GzipSink
import okio.buffer
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Test
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

class ApiClientTest {
    private val server = MockWebServer()

    @Before
    fun start() = server.startOnLoopback()

    @After
    fun stop() = server.close()

    private fun client(
        path: String = "/",
        token: String? = "secret",
    ) = ApiClient(OkHttpClient(), server.url(path), token)

    private fun answer(
        status: Int,
        body: String,
        vararg headers: Pair<String, String>,
    ) {
        val response = MockResponse.Builder().code(status).body(body)
        headers.forEach { (name, value) -> response.addHeader(name, value) }
        server.enqueue(response.build())
    }

    private inline fun <reified E : ApiException> failure(crossinline request: suspend () -> Unit): E =
        assertThrows(E::class.java) { runBlocking { request() } }

    @Test
    fun `reads an answer, whatever a newer server adds to it`() =
        runBlocking {
            answer(200, """{"version":"1.2.0","needsSetup":false,"passkeys":true,"colour":"blue"}""")

            assertEquals(
                ServerInfo("1.2.0", needsSetup = false, passkeys = true),
                client().get<ServerInfo>("api/server"),
            )
        }

    @Test
    fun `asks for packed answers and reads them`() =
        runBlocking {
            val body = Buffer()
            GzipSink(body).buffer().use { it.writeUtf8("""["Köln","Bonn"]""") }
            server.enqueue(
                MockResponse
                    .Builder()
                    .addHeader("Content-Encoding", "gzip")
                    .body(body)
                    .build(),
            )

            assertEquals(listOf("Köln", "Bonn"), client().get<List<String>>("api/sync"))
            assertEquals("gzip", server.takeRequest().headers["Accept-Encoding"])
        }

    @Test
    fun `sends the token and escapes the query`() =
        runBlocking {
            answer(200, "[]")

            client().get<List<String>>("api/timeline", mapOf("place" to "Köln & Bonn"))

            val request = server.takeRequest()
            assertEquals("Bearer secret", request.headers["Authorization"])
            assertEquals("Köln & Bonn", request.url.queryParameter("place"))
        }

    @Test
    fun `a player's requests carry the token, but only to the server`() {
        answer(200, "video")

        client().calls.newCall(Request.Builder().url(server.url("/api/x")).build()).execute().use {
            assertEquals("video", it.body.string())
        }

        assertEquals("Bearer secret", server.takeRequest().headers["Authorization"])
        val elsewhere = Request.Builder().url("http://elsewhere.test/").build()
        assertThrows(IllegalArgumentException::class.java) { client().calls.newCall(elsewhere) }
    }

    @Test
    fun `sends no token before the sign-in`() =
        runBlocking {
            answer(200, "[]")

            client(token = null).get<List<String>>("api/server")

            assertNull(server.takeRequest().headers["Authorization"])
        }

    @Test
    fun `keeps the path a proxy serves the server under`() =
        runBlocking {
            answer(204, "")
            answer(204, "")

            client("/photos/").send("DELETE", "api/devices/1")
            client("/photos").send("POST", "api/libraries/shared/leave")

            assertEquals("/photos/api/devices/1", server.takeRequest().url.encodedPath)
            assertEquals("/photos/api/libraries/shared/leave", server.takeRequest().url.encodedPath)
        }

    @Test
    fun `sends a body as JSON`() =
        runBlocking {
            answer(200, """{"name":"Anna"}""")

            assertEquals(Named("Anna"), client().send<Named, Named>("PATCH", "api/albums/1", Named("Bo")))

            val request = server.takeRequest()
            assertEquals("PATCH", request.method)
            assertEquals("application/json", request.headers["Content-Type"])
            assertEquals("""{"name":"Bo"}""", request.body?.utf8())
        }

    @Test
    fun `sends a body to be answered without one`() =
        runBlocking {
            answer(204, "")
            client().tell("PUT", "api/me/notice-settings", Named("Bo"))
            assertEquals("""{"name":"Bo"}""", server.takeRequest().body?.utf8())
        }

    @Test
    fun `does not take a page for the answer without a body`() {
        answer(200, "<html>Sign in to the Wi-Fi</html>")
        failure<ApiException.Unexpected> { client().send("DELETE", "api/devices/1") }
    }

    @Test
    fun `tells why the server refused`() {
        answer(429, """{"error":"too_many_attempts","message":"slow down"}""", "Retry-After" to "30")
        val slowed = failure<ApiException.Refused> { client().send("POST", "api/auth/device") }
        assertEquals(429, slowed.status)
        assertEquals("too_many_attempts", slowed.code)
        assertEquals(30.seconds, slowed.retryAfter)

        answer(409, """{"error":"duplicate_in_trash","message":"no","assetIds":["a","b"]}""")
        val refused = failure<ApiException.Refused> { client().send("POST", "api/commands") }
        assertEquals(listOf("a", "b"), refused.assetIds)
        assertNull(refused.retryAfter)
    }

    @Test
    fun `tells an answer that is not from Elea`() {
        answer(502, "<html>Bad gateway</html>")
        assertEquals(502, failure<ApiException.Unexpected> { client().get<ServerInfo>("api/server") }.status)

        answer(200, "<html>Welcome</html>")
        assertEquals(200, failure<ApiException.Unexpected> { client().get<ServerInfo>("api/server") }.status)

        answer(200, """{"version":"1.2.0"}""")
        assertEquals(200, failure<ApiException.Unexpected> { client().get<ServerInfo>("api/server") }.status)
    }

    @Test
    fun `does not follow a redirect with the token`() {
        answer(302, "", "Location" to server.url("/elsewhere").toString())

        assertEquals(302, failure<ApiException.Unexpected> { client().get<ServerInfo>("api/server") }.status)
        assertEquals(1, server.requestCount)
    }

    @Test
    fun `refuses to send the token to another server`() {
        val request = Request.Builder().url("https://example.com/api/me").build()

        assertThrows(IllegalArgumentException::class.java) { runBlocking { client().exchange(request) {} } }
    }

    @Test
    fun `tells when nobody answers`() {
        val stopped = server.url("/")
        server.close()
        failure<ApiException.Unreachable> {
            ApiClient(OkHttpClient(), stopped, null).get<ServerInfo>("api/server")
        }
    }

    @Test
    fun `tells when the connection breaks off within the answer`() {
        server.enqueue(
            MockResponse
                .Builder()
                .body("x".repeat(100_000))
                .onResponseBody(SocketEffect.CloseSocket())
                .build(),
        )
        failure<ApiException.Unreachable> { client().get<ServerInfo>("api/server") }
    }

    @Test
    fun `cancelling stops the request`() =
        runBlocking {
            val arrived = CompletableDeferred<Unit>()
            server.dispatcher =
                object : Dispatcher() {
                    override fun dispatch(request: RecordedRequest): MockResponse {
                        arrived.complete(Unit)
                        return MockResponse.Builder().onResponseStart(SocketEffect.Stall).build()
                    }
                }
            val request = launch { client().get<ServerInfo>("api/server") }
            withTimeout(5.seconds) {
                arrived.await()
                request.cancelAndJoin()
            }
        }

    @Test
    fun `cancelling stops an answer that is being read`() =
        runBlocking {
            server.enqueue(
                MockResponse
                    .Builder()
                    .body("first\nsecond\n")
                    .throttleBody(6, 1, TimeUnit.HOURS)
                    .build(),
            )
            val reading = CompletableDeferred<Unit>()
            val ended = CompletableDeferred<IOException>()
            val request =
                launch {
                    client().exchange(Request.Builder().url(client().url("api/events")).build(), silence = 1.hours) {
                        val source = it.body.source()
                        source.readUtf8Line()
                        reading.complete(Unit)
                        try {
                            source.readUtf8Line()
                        } catch (e: IOException) {
                            ended.complete(e)
                            throw e
                        }
                    }
                }
            withTimeout(5.seconds) {
                reading.await()
                request.cancelAndJoin()
                ended.await()
            }
            Unit
        }

    @Test
    fun `waits for the server no longer than asked`() {
        server.enqueue(MockResponse.Builder().onResponseStart(SocketEffect.Stall).build())
        val request = Request.Builder().url(client().url("api/events")).build()

        failure<ApiException.Unreachable> { client().exchange(request, silence = 50.milliseconds) {} }
    }

    @Test
    fun `an answer that takes long is waited for only where that is known`() =
        runBlocking {
            val slow = OkHttpClient.Builder().readTimeout(50, TimeUnit.MILLISECONDS).build()
            val client = ApiClient(slow, server.url("/"), "secret")
            repeat(2) {
                server.enqueue(
                    MockResponse
                        .Builder()
                        .headersDelay(300, TimeUnit.MILLISECONDS)
                        .body("""{"name":"Köln"}""")
                        .build(),
                )
            }
            failure<ApiException.Unreachable> { client.get<Named>("api/place") }
            assertEquals("Köln", client.ask<Named>("POST", "api/place", silence = 10.seconds).name)
            server.takeRequest()
            assertEquals("POST" to 0L, server.takeRequest().let { it.method to it.bodySize })
        }

    @Test
    fun `an address keeps its port and path`() {
        val client = ApiClient(OkHttpClient(), "https://photos.example:8470/elea/".toHttpUrl(), null)

        assertEquals("https://photos.example:8470/elea/api/me?a=1", client.url("api/me", mapOf("a" to "1")).toString())
    }

    @Serializable
    private data class Named(
        val name: String,
    )
}
