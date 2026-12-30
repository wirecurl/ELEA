package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.withContext
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import okhttp3.Request
import okio.ByteString.Companion.toByteString

private val SHA256 = Regex("[0-9a-f]{64}")

/** Where the settings of an edit or a preset name the table of an imported look. */
internal const val TABLE_OF_LOOK = "'$.adjustments.look.lut'"

/**
 * The user's presets and the tables of imported looks. What the server last told of them is there without it, too.
 */
public class Presets internal constructor(
    private val api: ApiClient,
    private val requests: Requests,
    private val database: Database,
    /** Emits whenever something in the store may have changed. */
    private val revision: Flow<Long>,
    private val onChange: () -> Unit,
) {
    /** A list of them in the JSON of the server, and again whenever it changed. */
    public val all: Flow<String> =
        revision.map { database.look(::readPresets) }.distinctUntilChanged().flowOn(Dispatchers.IO)

    /** Asks the server for them. Fails with an [ApiException] when it cannot be asked. */
    public suspend fun refresh() {
        val presets = requests.answered { api.get<JsonArray>(PATH) }.toString()
        withContext(Dispatchers.IO) { if (database.write { keepPresets(it, presets) }) onChange() }
    }

    /**
     * Keeps light and colour as a preset: [adjustments] in the JSON of the server. Without a [group] it is listed under
     * none. Fails with an [ApiException].
     */
    public suspend fun create(
        name: String,
        group: String?,
        adjustments: String,
    ) {
        val preset =
            buildJsonObject {
                put("name", name)
                put("group", group)
                put("adjustments", Json.parseToJsonElement(adjustments))
            }
        requests.answered { api.send<JsonObject, JsonObject>("POST", PATH, preset) }
        try {
            refresh()
        } catch (_: ApiException) {
            // It was made; the next time the list has it.
        }
    }

    /**
     * The table with this [sha256]; null when there is none. One the phone does not have is fetched, or is null as well
     * without [fetch]. Fails with an [ApiException] when the server cannot be asked.
     */
    public suspend fun table(
        sha256: String,
        fetch: Boolean = true,
    ): ByteArray? {
        if (!SHA256.matches(sha256)) return null
        withContext(Dispatchers.IO) { database.look { readTable(it, sha256) } }?.let { return it }
        if (!fetch) return null
        val request = Request.Builder().url(api.url("api/luts/$sha256")).build()
        val table =
            try {
                requests.answered { api.exchange(request) { it.body.bytes() } }
            } catch (e: ApiException.Refused) {
                if (e.status == 404) return null else throw e
            }
        // It would be kept for as long as something needs it.
        if (table.toByteString().sha256().hex() != sha256) return null
        withContext(Dispatchers.IO) { database.write { keepTable(it, sha256, table) } }
        return table
    }

    private companion object {
        const val PATH = "api/presets"
    }
}

internal fun readPresets(connection: SQLiteConnection): String =
    connection.query("SELECT list FROM presets") { it.getText(0) }.firstOrNull() ?: "[]"

/** Says whether they are others than before. */
internal fun keepPresets(
    connection: SQLiteConnection,
    list: String,
): Boolean {
    if (readPresets(connection) == list) return false
    connection.run("DELETE FROM presets")
    connection.run("INSERT INTO presets (list) VALUES (?)", list)
    // Those an edit needs stay, for the phone to draw it.
    connection.run(
        """
        DELETE FROM look_tables WHERE sha256 NOT IN (
            SELECT look FROM (
                SELECT json_extract(value, $TABLE_OF_LOOK) AS look FROM presets, json_each(list)
                UNION SELECT json_extract(settings, $TABLE_OF_LOOK) FROM edits
                UNION SELECT json_extract(settings, $TABLE_OF_LOOK) FROM change_edits
                UNION SELECT json_extract(json_extract(value, '$.settings'), $TABLE_OF_LOOK)
                    FROM assets, json_each(versions) WHERE versions IS NOT NULL
            ) WHERE look IS NOT NULL
        )
        """,
    )
    return true
}

internal fun readTable(
    connection: SQLiteConnection,
    sha256: String,
): ByteArray? =
    connection.query("SELECT content FROM look_tables WHERE sha256 = ?", sha256) { it.getBlob(0) }.firstOrNull()

internal fun keepTable(
    connection: SQLiteConnection,
    sha256: String,
    content: ByteArray,
): Unit = connection.run("INSERT OR IGNORE INTO look_tables (sha256, content) VALUES (?, ?)", sha256, content)
