package elea.backup

import elea.core.ApiClient
import elea.core.Me
import elea.core.SessionState
import elea.core.SignedInDevice
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import mockwebserver3.SocketEffect
import okhttp3.OkHttpClient
import java.net.InetAddress
import java.util.UUID

/** Signed in on [server] as the app's session is, down to noticing that the server signed the device out. */
internal class FakeSession(
    private val server: FakeServer,
) {
    val state = MutableStateFlow<SessionState>(SessionState.Starting)

    init {
        signIn()
    }

    fun signIn(
        device: String = "device",
        user: String = "user",
        path: String = "/",
    ) {
        val api = ApiClient(OkHttpClient(), server.url(path), token = device, ::expire)
        val me = Me(user, username = user, name = user, isAdmin = false, personalLibraryId = "library")
        state.value = SessionState.SignedIn(api, me, SignedInDevice(device, "Phone"))
    }

    private fun expire() =
        state.update { if (it is SessionState.SignedIn) SessionState.Expired(it.api.server, it.me) else it }
}

/** As much of the server as uploads need, after `docs/uploads.md`. */
internal class FakeServer {
    class Resource(
        val role: String,
        val sha256: String,
    )

    class Asset(
        val id: String,
        /** The device, by its token, and its local id. */
        val key: String,
        val resources: MutableList<Resource>,
    )

    class Upload(
        val request: RecordedRequest,
        var bytes: ByteArray = ByteArray(0),
        var answer: String? = null,
    )

    private val web = MockWebServer()
    val assets = mutableListOf<Asset>()
    val uploads = mutableMapOf<String, Upload>()
    val requests = mutableListOf<RecordedRequest>()

    /** The hashes of what the user deleted for good. */
    val deleted = mutableSetOf<String>()

    /** What the device said of its backup, and when the user had [deleted] forgotten. */
    val reports = mutableListOf<BackupReport>()
    var forgottenAt: String? = null

    /** May answer in the server's place. */
    var instead: (RecordedRequest) -> MockResponse? = { null }

    fun start() {
        web.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse =
                    synchronized(this@FakeServer) {
                        requests += request
                        instead(request) ?: answer(request)
                    }
            }
        // `localhost` is also `::1`, where another program may listen on the same port.
        web.start(InetAddress.getByAddress("127.0.0.1", byteArrayOf(127, 0, 0, 1)), 0)
    }

    fun stop() = web.close()

    fun url(path: String) = web.url(path)

    fun shas(): List<String> = assets.flatMap { it.resources }.map { it.sha256 }

    /** The whole files that were sent, by name, in order. */
    fun sent(): List<String> =
        requests
            .filter { it.method == "POST" && it.url.encodedPath.endsWith("api/uploads") }
            .mapNotNull { it.headers["Elea-Filename"] }

    private fun answer(request: RecordedRequest): MockResponse {
        val path = request.url.encodedPath.substringAfter("api/")
        val id = path.substringAfter("uploads/", "")
        return when {
            path == "server" -> {
                json(200, """{"version":"1","needsSetup":false,"passkeys":false}""")
            }

            path == "devices/current/backup" -> {
                reports += Json.decodeFromString<BackupReport>(request.bytes().decodeToString())
                json(200, """{"deletedFilesForgottenAt":${forgottenAt?.let { "\"$it\"" }}}""")
            }

            path == "uploads/check" -> {
                check(request)
            }

            path == "assets/move" -> {
                MockResponse(204)
            }

            path == "commands" -> {
                json(200, """{"id":"1","appliedAt":"2024-01-01T00:00:00Z"}""")
            }

            path == "uploads" && request.headers["Upload-Complete"] == "?0" -> {
                create(request)
            }

            path == "uploads" -> {
                import(request, request.bytes())
            }

            else -> {
                val upload =
                    uploads[id]
                        ?: return if (request.method == "HEAD") MockResponse(404) else error(404, "upload_not_found")
                when (request.method) {
                    "HEAD" -> {
                        MockResponse
                            .Builder()
                            .code(204)
                            .addHeader("Upload-Offset", upload.bytes.size)
                            .addHeader("Upload-Length", upload.request.headers["Upload-Length"].orEmpty())
                            .addHeader("Upload-Complete", if (upload.answer == null) "?0" else "?1")
                            .build()
                    }

                    "PATCH" -> {
                        append(upload, request)
                    }

                    else -> {
                        uploads.remove(id)
                        MockResponse(204)
                    }
                }
            }
        }
    }

    private fun check(request: RecordedRequest): MockResponse {
        val items =
            Json
                .parseToJsonElement(request.bytes().decodeToString())
                .jsonObject
                .getValue("items")
                .jsonArray
        val found =
            items.joinToString(",") { item ->
                val fields = item.jsonObject.mapValues { it.value.jsonPrimitive.content }
                val byKey = assets.find { it.key == request.key(fields["localId"]) }?.resources.orEmpty()
                when {
                    byKey.any { it.role == fields["role"] } -> """{"found":"key"}"""
                    fields["sha256"] in shas() -> """{"found":"sha256"}"""
                    else -> """{"found":null,"deleted":${fields["sha256"] in deleted}}"""
                }
            }
        return json(200, """{"items":[$found]}""")
    }

    private fun create(request: RecordedRequest): MockResponse {
        val id = UUID.randomUUID().toString()
        uploads[id] = Upload(request)
        return MockResponse
            .Builder()
            .code(201)
            .addHeader("Location", "/api/uploads/$id")
            .addHeader("Upload-Offset", 0)
            .build()
    }

    private fun append(
        upload: Upload,
        request: RecordedRequest,
    ): MockResponse {
        if (request.headers["Upload-Offset"]?.toInt() != upload.bytes.size) return error(409, "upload_offset_mismatch")
        upload.answer?.let { return json(201, it) }
        upload.bytes += request.bytes()
        if (request.headers["Upload-Complete"] != "?1") {
            return MockResponse
                .Builder()
                .code(204)
                .addHeader("Upload-Offset", upload.bytes.size)
                .build()
        }
        return import(upload.request, upload.bytes).also { upload.answer = it.body?.let { body -> text(body) } }
    }

    private fun text(body: mockwebserver3.MockResponseBody) = okio.Buffer().also { body.writeTo(it) }.readUtf8()

    private fun import(
        request: RecordedRequest,
        bytes: ByteArray,
    ): MockResponse {
        val sha256 = sha256(bytes)
        deleted -= sha256
        val key = request.key(request.headers["Elea-Local-Id"])
        val resource = Resource(request.headers["Elea-Resource-Role"].orEmpty(), sha256)
        val known = assets.find { it.key == key } ?: assets.find { asset -> asset.has(sha256) }
        val asset =
            known?.also { if (!it.has(sha256)) it.resources += resource }
                ?: Asset(UUID.randomUUID().toString(), key, mutableListOf(resource)).also { assets += it }
        return json(201, """{"assetId":"${asset.id}","outcome":"created"}""")
    }

    private fun RecordedRequest.key(localId: String?) = "${headers["Authorization"]} $localId"

    private fun Asset.has(sha256: String) = resources.any { it.sha256 == sha256 }

    companion object {
        fun json(
            status: Int,
            body: String,
        ) = MockResponse
            .Builder()
            .code(status)
            .body(body)
            .build()

        fun error(
            status: Int,
            code: String,
        ) = json(status, """{"error":"$code","message":"no"}""")

        val HANG_UP =
            MockResponse
                .Builder()
                .onResponseStart(SocketEffect.CloseSocket())
                .build()

        fun RecordedRequest.bytes(): ByteArray = body?.toByteArray() ?: ByteArray(0)
    }
}
