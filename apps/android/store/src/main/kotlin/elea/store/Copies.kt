package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.addJsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import okhttp3.Request
import java.io.File
import java.io.IOException
import java.net.URLDecoder

/** The most photos and videos the server copies at once. */
public const val MOST_COPIES: Int = 500

/** How many characters it writes on a photo at most. */
public const val LONGEST_COPY_TEXT: Int = 80

/** How copies to pass on are to be. */
public data class CopyWish(
    /** The pixels of the longer side of a photo at most, for a video its light version; null for full size. */
    val longestSide: Int?,
    val keepsPlace: Boolean,
    /** What is written on photos; null for nothing. */
    val text: String?,
    /** The states to copy a single photo in, in this order; none for photos and videos as they show. */
    val versions: List<PhotoState> = emptyList(),
)

/** What one copy is of: the asset with this [key], or in the [version] at this place in [CopyWish.versions]. */
public data class CopyItem(
    val key: Long,
    val version: Int? = null,
)

/** The copies this makes of the assets with these [keys]. */
public fun CopyWish.itemsOf(keys: List<Long>): List<CopyItem> =
    keys.flatMap { key ->
        if (versions.isEmpty()) listOf(CopyItem(key)) else versions.indices.map { CopyItem(key, it) }
    }

/** What is suggested for the next copies. That a place was kept is not remembered. */
@Serializable
public data class LastCopies(
    val longestSide: Int? = 2048,
    val text: String = "",
)

/** Copies the server makes, of the assets it has under these ids, by their keys. */
public data class CopyOrder(
    val id: String,
    val assets: Map<Long, String>,
)

/** How far the server is with copies. */
public data class CopyProgress(
    val total: Int,
    val made: Int,
    /** Those that could not be made. */
    val failed: Set<CopyItem>,
) {
    val isDone: Boolean get() = made + failed.size >= total
}

/**
 * Copies of photos and videos to pass on, which do not tell where they were taken or with what. The server makes them
 * and keeps them only while somebody asks for them. What fails does so with an [ApiException].
 */
public class Copies internal constructor(
    private val api: ApiClient,
    private val requests: Requests,
    private val database: Database,
    private val file: File,
    /** Has the server hear of every change made here. */
    private val deliver: suspend () -> Unit,
) {
    /**
     * Orders copies of the assets with these [keys]; null when the server does not have one of them any more. It first
     * hears of the changes that wait for it, or a copy could show what an edit took away.
     */
    public suspend fun order(
        keys: List<Long>,
        wish: CopyWish,
    ): CopyOrder? {
        deliver()
        val assets =
            withContext(Dispatchers.IO) {
                database.look { connection ->
                    keys.associateWith { key ->
                        connection.query("SELECT id FROM assets WHERE key = ?", key) { it.getText(0) }.firstOrNull()
                    }
                }
            }.mapValues { (_, id) -> id ?: return null }
        val body =
            buildJsonObject {
                putJsonArray("assetIds") { assets.values.forEach(::add) }
                wish.longestSide?.let { put("longestSide", it) }
                put("keepPlace", wish.keepsPlace)
                wish.text?.let { put("text", it) }
                if (wish.versions.isNotEmpty()) {
                    putJsonArray("versions") {
                        for (state in wish.versions) {
                            val (settings, style) = state.settings.toSend
                            addJsonObject {
                                put("edit", settings)
                                style?.let { put("style", it) }
                            }
                        }
                    }
                }
            }
        return try {
            CopyOrder(requests.answered { api.send<JsonObject, Ordered>("POST", PATH, body) }.id, assets)
        } catch (e: ApiException.Refused) {
            if (e.code == "asset_not_found") null else throw e
        }
    }

    /** Who does not ask for two minutes loses them, which the server then refuses with `copy_not_found`. */
    public suspend fun progress(order: CopyOrder): CopyProgress {
        val told = requests.answered { api.get<Told>("$PATH/${order.id}") }
        val failed = told.failed.toSet()
        val assets =
            order.assets
                .filterValues { it in failed }
                .keys
                .map { CopyItem(it) }
        // Versions are ordered of a single photo.
        val versions = told.failedVersions.map { CopyItem(order.assets.keys.single(), it) }
        return CopyProgress(told.total, told.made, (assets + versions).toSet())
    }

    /**
     * Writes the copy of this [item] into [directory], under the name the server gives it, and tells
     * [onBytes] how much is there. Null when the user does not see the asset any more. Fails with [NoRoom] when the
     * phone cannot keep it; then nothing is left of it.
     */
    public suspend fun save(
        order: CopyOrder,
        item: CopyItem,
        directory: File,
        onBytes: (Long) -> Unit,
    ): SavedFile? =
        withContext(Dispatchers.IO) {
            val version = item.version?.let { mapOf("version" to "$it") }.orEmpty()
            val url = api.url("$PATH/${order.id}/files/${order.assets.getValue(item.key)}", version)
            val request = Request.Builder().url(url).build()
            val partial = directory.resolve("partial")
            try {
                requests.answered {
                    api.exchange(request) { response ->
                        // What a hotel's sign-in page answers is not the file.
                        val name = nameIn(response.header("Content-Disposition"))
                        if (name == null) throw ApiException.Unexpected(response.code)
                        copy(response.body.byteStream(), partial, onBytes)
                        val file = directory.resolve(name)
                        if (!partial.renameTo(file)) throw NoRoom(IOException("cannot write $file"))
                        SavedFile(file, response.body.contentType()?.let { "${it.type}/${it.subtype}" })
                    }
                }
            } catch (e: ApiException.Refused) {
                if (e.code == "asset_not_found") null else throw e
            } finally {
                partial.delete()
            }
        }

    /** Tells the server that nobody wants the copies of [order] any more. */
    public fun forget(order: CopyOrder) {
        requests.scope.launch {
            try {
                requests.answered { api.send("DELETE", "$PATH/${order.id}") }
            } catch (_: ApiException) {
                // It lets go of them by itself after a while.
            }
        }
    }

    public suspend fun last(): LastCopies =
        withContext(Dispatchers.IO) {
            try {
                if (file.exists()) JSON.decodeFromString(file.readText()) else LastCopies()
            } catch (_: IOException) {
                LastCopies()
            } catch (_: SerializationException) {
                LastCopies()
            }
        }

    public suspend fun remember(last: LastCopies): Unit =
        withContext(Dispatchers.IO) {
            try {
                file.writeText(JSON.encodeToString(last))
            } catch (_: IOException) {
                // Then the one before is suggested, or none.
            }
        }

    @Serializable
    private class Ordered(
        val id: String,
    )

    @Serializable
    private class Told(
        val total: Int,
        val made: Int,
        val failed: List<String>,
        val failedVersions: List<Int> = emptyList(),
    )

    private companion object {
        const val PATH = "api/copies"
        val JSON = Json { ignoreUnknownKeys = true }

        /** The name for the file in a `Content-Disposition` header as the server writes it. */
        fun nameIn(header: String?): String? {
            val encoded = header?.substringAfter("filename*=UTF-8''", "")?.substringBefore(';')?.trim()
            if (encoded.isNullOrEmpty()) return null
            return try {
                // In a header a plus is one, not a space as in an address.
                safeFileName(URLDecoder.decode(encoded.replace("+", "%2B"), "UTF-8")).ifEmpty { null }
            } catch (_: IllegalArgumentException) {
                null
            }
        }
    }
}
