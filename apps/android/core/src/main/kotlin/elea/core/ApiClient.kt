package elea.core

import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.DeserializationStrategy
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.SerializationStrategy
import kotlinx.serialization.json.Json
import kotlinx.serialization.serializer
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.io.IOException
import kotlin.coroutines.resumeWithException
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

/**
 * Speaks to the server at [server], signed in with the device token [token] unless it is null. Every failure is an
 * [ApiException]. [onSignedOut] is called on any thread when the server no longer accepts the token.
 */
public class ApiClient(
    http: OkHttpClient,
    public val server: HttpUrl,
    private val token: String?,
    private val onSignedOut: () -> Unit = {},
) {
    // A redirect would carry the request, and with it the token, to an address the user never entered.
    private val http = http.newBuilder().followRedirects(false).build()

    /** The address of [path], such as `api/me`, below the server's. */
    public fun url(
        path: String,
        query: Map<String, String> = emptyMap(),
    ): HttpUrl {
        val builder = server.newBuilder().addPathSegments(path)
        query.forEach { (name, value) -> builder.addQueryParameter(name, value) }
        return builder.build()
    }

    public suspend inline fun <reified T> get(
        path: String,
        query: Map<String, String> = emptyMap(),
    ): T = get(path, query, serializer<T>())

    public suspend fun <T> get(
        path: String,
        query: Map<String, String>,
        answer: DeserializationStrategy<T>,
    ): T = json(Request.Builder().url(url(path, query)).build(), answer)

    /** Sends [body] as JSON and reads the JSON answer. */
    public suspend inline fun <reified B, reified T> send(
        method: String,
        path: String,
        body: B,
    ): T = send(method, path, body, serializer<B>(), serializer<T>())

    public suspend fun <B, T> send(
        method: String,
        path: String,
        body: B,
        content: SerializationStrategy<B>,
        answer: DeserializationStrategy<T>,
    ): T {
        val bytes = JSON.encodeToString(content, body).encodeToByteArray().toRequestBody(JSON_TYPE)
        return json(request(method, path, bytes), answer)
    }

    /** Sends a request without a body and reads the JSON answer, before which the server may be silent for so long. */
    public suspend inline fun <reified T> ask(
        method: String,
        path: String,
        silence: Duration,
        query: Map<String, String> = emptyMap(),
    ): T = ask(method, path, silence, query, serializer<T>())

    public suspend fun <T> ask(
        method: String,
        path: String,
        silence: Duration,
        query: Map<String, String>,
        answer: DeserializationStrategy<T>,
    ): T = json(request(method, path, null, query), answer, silence)

    /** Sends [body] as JSON to be answered without a body. */
    public suspend inline fun <reified B> tell(
        method: String,
        path: String,
        body: B,
    ): Unit = tell(method, path, body, serializer<B>())

    public suspend fun <B> tell(
        method: String,
        path: String,
        body: B,
        content: SerializationStrategy<B>,
    ): Unit = send(method, path, JSON.encodeToString(content, body).encodeToByteArray().toRequestBody(JSON_TYPE))

    /** Sends a request whose answer has no body. */
    public suspend fun send(
        method: String,
        path: String,
        body: RequestBody? = null,
    ): Unit =
        exchange(request(method, path, body)) {
            // A hotel's sign-in page answers 200 and has done nothing of the sort.
            if (it.code != NO_CONTENT) throw ApiException.Unexpected(it.code)
        }

    /**
     * Sends [request] with the token and hands an answer in the 200s to [read] on a thread that may block; the answer
     * is closed afterwards. Cancelling the coroutine cancels the request, also while the answer is being read.
     * [silence] is how long the server may send nothing, for answers such as an event stream.
     */
    public suspend fun <T> exchange(
        request: Request,
        silence: Duration? = null,
        read: (Response) -> T,
    ): T {
        val client = silence?.let { http.newBuilder().readTimeout(it).build() } ?: http
        return client.newCall(signed(request)).answer { response ->
            if (!response.isSuccessful) throw refusal(response).also(::notice)
            read(response)
        }
    }

    /** Sends requests to the server with the token, for what does its own loading, such as a video player. */
    public val calls: Call.Factory = Call.Factory { this.http.newCall(signed(it)) }

    private fun signed(request: Request): Request {
        val url = request.url
        require(url.scheme == server.scheme && url.host == server.host && url.port == server.port) {
            "the token is only for the server it was made by"
        }
        return request.newBuilder().apply { token?.let { header("Authorization", "Bearer $it") } }.build()
    }

    private fun notice(refusal: ApiException) {
        // A proxy may answer 401 too, which says nothing about the token.
        if (token != null && refusal is ApiException.Refused && refusal.code == "unauthenticated") onSignedOut()
    }

    private fun request(
        method: String,
        path: String,
        body: RequestBody?,
        query: Map<String, String> = emptyMap(),
    ): Request {
        val sent = body ?: if (method in METHODS_WITH_BODY) ByteArray(0).toRequestBody() else null
        return Request
            .Builder()
            .url(url(path, query))
            .method(method, sent)
            .build()
    }

    private suspend fun <T> json(
        request: Request,
        answer: DeserializationStrategy<T>,
        silence: Duration? = null,
    ): T =
        exchange(request, silence) {
            try {
                JSON.decodeFromString(answer, it.body.string())
            } catch (e: SerializationException) {
                throw ApiException.Unexpected(it.code, e)
            }
        }

    private fun refusal(response: Response): ApiException =
        try {
            val body = JSON.decodeFromString<ErrorBody>(response.body.string())
            ApiException.Refused(
                status = response.code,
                code = body.error,
                assetIds = body.assetIds,
                retryAfter = response.header("Retry-After")?.toLongOrNull()?.seconds,
                message = body.message,
            )
        } catch (e: SerializationException) {
            ApiException.Unexpected(response.code, e)
        }

    @Serializable
    private class ErrorBody(
        val error: String,
        val message: String,
        val assetIds: List<String> = emptyList(),
    )

    private companion object {
        /** A newer server may send fields this client does not know. */
        val JSON = Json { ignoreUnknownKeys = true }
        val JSON_TYPE = "application/json".toMediaType()
        const val NO_CONTENT = 204
        val METHODS_WITH_BODY = setOf("POST", "PUT", "PATCH")
    }
}

/** Sends the call and hands the answer to [read] on one of OkHttp's threads. */
private suspend fun <T> Call.answer(read: (Response) -> T): T =
    suspendCancellableCoroutine { continuation ->
        continuation.invokeOnCancellation { cancel() }
        enqueue(
            object : Callback {
                override fun onFailure(
                    call: Call,
                    e: IOException,
                ) = continuation.resumeWithException(ApiException.Unreachable(e))

                override fun onResponse(
                    call: Call,
                    response: Response,
                ) = continuation.resumeWith(
                    runCatching {
                        try {
                            response.use(read)
                        } catch (e: IOException) {
                            throw ApiException.Unreachable(e)
                        }
                    },
                )
            },
        )
    }
