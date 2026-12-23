package elea.core

import kotlinx.coroutines.runBlocking
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.HttpUrl.Companion.toHttpUrl
import okhttp3.OkHttpClient
import okhttp3.tls.HandshakeCertificates
import okhttp3.tls.HeldCertificate
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Test
import java.net.InetAddress
import java.net.ServerSocket
import kotlin.concurrent.thread
import kotlin.time.Duration.Companion.seconds

class AuthTest {
    private val server = MockWebServer()

    @Before
    fun start() = server.startOnLoopback()

    @After
    fun stop() = server.close()

    private fun check(
        status: Int,
        body: String,
        path: String = "/",
    ): Problem? {
        server.enqueue(MockResponse(code = status, body = body))
        return runBlocking { ApiClient(OkHttpClient(), server.url(path), null).checkServer() }
    }

    private fun info(needsSetup: Boolean) = """{"version":"1.0.0","needsSetup":$needsSetup,"passkeys":false}"""

    @Test
    fun `accepts an Elea server and asks below the path of its address`() {
        assertNull(check(200, info(needsSetup = false), "/photos/"))
        assertEquals("/photos/api/server", server.takeRequest().url.encodedPath)
    }

    @Test
    fun `tells what else can answer`() {
        assertEquals(Problem.NeedsSetup, check(200, info(needsSetup = true)))
        assertEquals(Problem.NotElea, check(200, "<html>Router</html>"))
        assertEquals(Problem.NotElea, check(404, "<html>Not found</html>"))
        assertEquals(Problem.NotElea, check(404, """{"message":"Cannot GET","error":"Not Found","statusCode":404}"""))
        assertEquals(Problem.Unreachable, check(502, "<html>Bad gateway</html>"))
        assertEquals(Problem.ServerFailed, check(500, """{"error":"internal","message":"database"}"""))
        assertEquals(Problem.Redirected, check(301, ""))
    }

    @Test
    fun `tells a certificate nobody vouches for`() {
        val certificate = HeldCertificate.Builder().addSubjectAlternativeName(server.hostName).build()
        server.useHttps(
            HandshakeCertificates
                .Builder()
                .heldCertificate(certificate)
                .build()
                .sslSocketFactory(),
        )

        assertEquals(Problem.UntrustedCertificate, check(200, info(needsSetup = false)))
    }

    @Test
    fun `tells a certificate made for another name`() {
        val certificate = HeldCertificate.Builder().addSubjectAlternativeName("other.example").build()
        val chain = HandshakeCertificates.Builder().heldCertificate(certificate).build()
        val trusting = HandshakeCertificates.Builder().addTrustedCertificate(certificate.certificate).build()
        server.useHttps(chain.sslSocketFactory())
        val http = OkHttpClient.Builder().sslSocketFactory(trusting.sslSocketFactory(), trusting.trustManager).build()

        val problem = runBlocking { ApiClient(http, server.url("/"), null).checkServer() }

        assertEquals(Problem.UntrustedCertificate, problem)
    }

    @Test
    fun `tells a server that speaks plain HTTP at an https address`() {
        // MockWebServer drops what is no request, often before its bytes are read, which looks like no server at all.
        ServerSocket(0, 0, InetAddress.getLoopbackAddress()).use { plain ->
            thread {
                generateSequence { runCatching { plain.accept() }.getOrNull() }.forEach {
                    it.use { socket ->
                        socket.getInputStream().read(ByteArray(65536))
                        socket.getOutputStream().write("HTTP/1.1 400 Bad Request\r\n\r\n".toByteArray())
                    }
                }
            }
            val https = "https://127.0.0.1:${plain.localPort}".toHttpUrl()

            val problem = runBlocking { ApiClient(OkHttpClient(), https, null).checkServer() }

            assertEquals(Problem.NoHttps, problem)
        }
    }

    @Test
    fun `tells when nobody answers`() {
        val stopped = server.url("/")
        server.close()

        val problem = runBlocking { ApiClient(OkHttpClient(), stopped, null).checkServer() }

        assertEquals(Problem.Unreachable, problem)
    }

    @Test
    fun `translates refusals of a sign-in`() {
        fun refused(
            status: Int,
            code: String,
        ) = ApiException.Refused(status, code, emptyList(), 30.seconds, "").problem()
        assertEquals(Problem.WrongCredentials, refused(401, "invalid_credentials"))
        assertEquals(Problem.TooManyAttempts(30.seconds), refused(429, "too_many_attempts"))
        assertEquals(Problem.Expired, refused(400, "invalid_code"))
        assertEquals(Problem.ServerFailed, refused(400, "invalid_request"))
    }

    @Test
    fun `opens the page the server names, relative to its address or not`() {
        fun page(url: String): String {
            server.enqueue(MockResponse(body = """{"url":"$url"}"""))
            val api = ApiClient(OkHttpClient(), server.url("/elea/"), null)
            return runBlocking { api.startAppSignIn("http://127.0.0.1:1/callback", "s", "c", "Pixel") }.toString()
        }

        assertEquals(
            "https://photos.example/app-sign-in?request=x",
            page("https://photos.example/app-sign-in?request=x"),
        )
        assertEquals(server.url("/app-sign-in?request=x").toString(), page("/app-sign-in?request=x"))
        assertEquals(server.url("/elea/app-sign-in?request=x").toString(), page("app-sign-in?request=x"))
        val refused = assertThrows(ApiException.Unexpected::class.java) { page("javascript:alert(1)") }
        assertEquals(Problem.NotElea, refused.problem())
    }
}
