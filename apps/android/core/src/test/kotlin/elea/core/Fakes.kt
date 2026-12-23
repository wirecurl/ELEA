package elea.core

import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import java.io.IOException
import java.net.InetAddress

/** Under the address itself: `localhost` is also `::1`, where another program may listen on the same port. */
internal fun MockWebServer.startOnLoopback() =
    start(InetAddress.getByAddress("127.0.0.1", byteArrayOf(127, 0, 0, 1)), 0)

/** Seals by turning the bits around, which is enough to see what went through the box. */
internal class FakeBox : SecretBox {
    var broken = false
    var lost = false

    override fun seal(plain: ByteArray): ByteArray {
        if (broken) throw IOException("no key")
        return plain.map { (it.toInt() xor 0x55).toByte() }.toByteArray()
    }

    override fun open(sealed: ByteArray): ByteArray? = if (lost) null else seal(sealed)
}

/** As much of an Elea server as signing in and out needs. */
internal class FakeServer {
    private val server = MockWebServer()
    private var created = 0
    val devices = mutableSetOf<String>()
    val requests = mutableListOf<RecordedRequest>()
    var name = "Anna"
    var meFails = false

    /** Sent instead of any other answer. */
    var answer: MockResponse? = null

    /** The verifier's challenge of the sign-in through the browser. */
    var challenge: String? = null

    val url by lazy { server.url("/") }

    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest) = synchronized(requests) { answer(request) }
            }
        server.startOnLoopback()
        url
    }

    fun close() = server.close()

    private fun answer(request: RecordedRequest): MockResponse {
        requests += request
        answer?.let { return it }
        val body = request.body?.utf8().orEmpty()
        val device =
            request.headers["Authorization"]
                ?.removePrefix("Bearer token-")
                ?.let { "device-$it" }
                ?.takeIf(devices::contains)
        return when ("${request.method} ${request.url.encodedPath}") {
            "POST /api/auth/device" -> {
                val right =
                    "\"username\":\"anna\",\"password\":\"correct\"" in body && "\"platform\":\"android\"" in body
                if (right) signedIn() else refused(401, "invalid_credentials")
            }

            "POST /api/auth/app-sign-ins" -> {
                challenge = Regex("\"codeChallenge\":\"([^\"]*)\"").find(body)?.groupValues?.get(1)
                MockResponse(body = """{"url":"/app-sign-in?request=r"}""")
            }

            "POST /api/auth/device/code" -> {
                val verifier = Regex("\"codeVerifier\":\"([^\"]*)\"").find(body)?.groupValues?.get(1)
                val right = "\"code\":\"the-code\"" in body && verifier?.let(Pkce::challenge) == challenge
                if (right) signedIn() else refused(400, "invalid_code")
            }

            "GET /api/me" -> {
                when {
                    device == null -> refused(401, "unauthenticated")
                    meFails -> refused(500, "internal")
                    else -> MockResponse(body = me())
                }
            }

            else -> {
                val id = request.url.pathSegments.last()
                when {
                    request.method != "DELETE" || device == null -> refused(401, "unauthenticated")
                    devices.remove(id) -> MockResponse(code = 204)
                    else -> refused(404, "device_not_found")
                }
            }
        }
    }

    private fun signedIn(): MockResponse {
        created += 1
        devices += "device-$created"
        return MockResponse(code = 201, body = """{"deviceId":"device-$created","token":"token-$created"}""")
    }

    private fun me() = """{"id":"u1","username":"anna","name":"$name","isAdmin":false,"personalLibraryId":"l1"}"""

    private fun refused(
        status: Int,
        code: String,
    ) = MockResponse(code = status, body = """{"error":"$code","message":""}""")
}
