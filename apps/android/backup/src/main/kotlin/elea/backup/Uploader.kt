package elea.backup

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import okhttp3.HttpUrl
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.Request
import okhttp3.RequestBody
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import okio.BufferedSink
import java.time.Instant
import kotlin.time.Duration.Companion.minutes

/** Uploads single files as `docs/uploads.md` describes it. */
internal class Uploader(
    private val client: ApiClient,
    /** Files up to this size go up in one request, larger ones in parts of it, which proxies with a limit let pass. */
    private val partSize: Long = PART_SIZE,
) {
    /** Remembers where an interrupted upload goes on. */
    interface Resume {
        /** The id the server gave the upload of these bytes, if one was begun. */
        var uploadId: String?
    }

    /** Asks which of [items] the server has; the answers are in the same order. */
    suspend fun check(items: List<UploadCheckItem>): List<Found?> {
        val answer = client.send<UploadCheck, UploadChecked>("POST", "api/uploads/check", UploadCheck(items))
        if (answer.items.size != items.size) throw ApiException.Unexpected(HTTP_OK)
        return answer.items.map { it.found }
    }

    /**
     * Uploads [file] and returns the id of its asset, or null when [goOn] said between two parts to stop here.
     * Throws [ApiException], whose cause is a [FileChanged] when the file is to blame.
     */
    suspend fun upload(
        facts: FileFacts,
        file: CheckedFile,
        resume: Resume,
        onProgress: (Long) -> Unit,
        goOn: suspend () -> Boolean,
    ): String? {
        if (file.size <= partSize) return plain(facts, file, onProgress)
        val begun = resume.uploadId?.let { found(it, file.size) }
        val id = begun?.id ?: create(facts, file.size).also { resume.uploadId = it }
        try {
            file.skipTo(begun?.offset ?: 0)
            onProgress(file.position)
            while (true) {
                val count = minOf(partSize, file.size - file.position)
                val last = file.position + count == file.size
                val answer = append(id, file, count, last, onProgress)
                if (last) return answer
                if (!goOn()) return null
            }
        } catch (e: FileChanged) {
            cancel(id)
            throw ApiException.Unreachable(e)
        } catch (e: ApiException) {
            if (e.fileChanged) cancel(id)
            throw e
        }
    }

    private suspend fun plain(
        facts: FileFacts,
        file: CheckedFile,
        onProgress: (Long) -> Unit,
    ): String {
        val body = Part(file, file.size, WHOLE_FILE, onProgress)
        val request =
            Request
                .Builder()
                .url(client.url("api/uploads"))
                .facts(facts)
                .post(body)
                .build()
        return client.exchange(request, ANSWER_TIMEOUT, ::assetId)
    }

    private suspend fun create(
        facts: FileFacts,
        size: Long,
    ): String {
        val request =
            Request
                .Builder()
                .url(client.url("api/uploads"))
                .facts(facts)
                .header("Upload-Complete", "?0")
                .header("Upload-Length", size.toString())
                .post(ByteArray(0).toRequestBody())
                .build()
        return client.exchange(request, ANSWER_TIMEOUT) { response ->
            // Only the id counts: behind a proxy that serves Elea under a path, the location lacks that path.
            val id = response.header("Location")?.substringAfterLast('/')
            // It becomes part of an address, so nothing but an id is taken.
            if (id == null || !UPLOAD_ID.matches(id)) throw ApiException.Unexpected(response.code)
            id
        }
    }

    private class Begun(
        val id: String,
        val offset: Long,
    )

    /** Where the upload [id] stands, or null when the server no longer has it or has it for another size. */
    private suspend fun found(
        id: String,
        size: Long,
    ): Begun? {
        val request =
            Request
                .Builder()
                .url(address(id))
                .head()
                .build()
        return try {
            client.exchange(request, ANSWER_TIMEOUT) { response ->
                val offset = response.header("Upload-Offset")?.toLongOrNull()
                val length = response.header("Upload-Length")?.toLongOrNull()
                if (offset == null || offset !in 0..size || length != size) null else Begun(id, offset)
            }
        } catch (e: ApiException) {
            if (e.status == HTTP_NOT_FOUND) null else throw e
        }
    }

    /** Sends the next [count] bytes; the [last] ones, or none if only their answer was lost, return the asset's id. */
    private suspend fun append(
        id: String,
        file: CheckedFile,
        count: Long,
        last: Boolean,
        onProgress: (Long) -> Unit,
    ): String? {
        val request =
            Request
                .Builder()
                .url(address(id))
                .header("Upload-Offset", file.position.toString())
                .header("Upload-Complete", if (last) "?1" else "?0")
                .patch(Part(file, count, PARTIAL_UPLOAD, onProgress))
                .build()
        return client.exchange(request, ANSWER_TIMEOUT) { if (last) assetId(it) else null }
    }

    private suspend fun cancel(id: String) {
        try {
            client.send("DELETE", "api/uploads/$id")
        } catch (_: ApiException) {
            // The server drops it by itself a day later.
        }
    }

    private fun address(id: String): HttpUrl = client.url("api/uploads/$id")

    private fun Request.Builder.facts(facts: FileFacts) =
        apply {
            header("Elea-Resource-Role", facts.role.header)
            header("Elea-Local-Id", facts.localId)
            header("Elea-Filename", percentEncoded(facts.name))
            header("Elea-Created", Instant.ofEpochMilli(facts.createdMillis).toString())
            facts.cameraPhoto?.let { header("Elea-Camera-Photo", if (it) "?1" else "?0") }
            facts.library?.let { header("Elea-Library", it) }
        }

    private class Part(
        private val file: CheckedFile,
        private val count: Long,
        private val type: okhttp3.MediaType,
        private val onProgress: (Long) -> Unit,
    ) : RequestBody() {
        override fun contentType() = type

        override fun contentLength() = count

        /** The file is read once, so OkHttp must not send the request again by itself. */
        override fun isOneShot() = true

        override fun writeTo(sink: BufferedSink) = file.write(sink, count, onProgress)
    }

    companion object {
        const val PART_SIZE = 32L * 1024 * 1024

        /** The server reads a whole video before it answers the last part. */
        private val ANSWER_TIMEOUT = 5.minutes
        private const val HTTP_OK = 200
        private const val HTTP_NOT_FOUND = 404
        private val WHOLE_FILE = "application/octet-stream".toMediaType()
        private val PARTIAL_UPLOAD = "application/partial-upload".toMediaType()
        private val UPLOAD_ID = Regex("[0-9a-fA-F-]{36}")
        private val JSON = Json { ignoreUnknownKeys = true }

        private fun assetId(response: Response): String =
            try {
                JSON.decodeFromString<Uploaded>(response.body.string()).assetId
            } catch (e: SerializationException) {
                throw ApiException.Unexpected(response.code, e)
            }
    }
}

internal val ApiException.status: Int?
    get() =
        when (this) {
            is ApiException.Refused -> status
            is ApiException.Unexpected -> status
            is ApiException.Unreachable -> null
        }

internal val ApiException.fileChanged: Boolean get() = this is ApiException.Unreachable && cause is FileChanged
