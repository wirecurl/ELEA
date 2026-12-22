package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.execSQL
import elea.core.ApiException
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import kotlin.uuid.ExperimentalUuidApi
import kotlin.uuid.Uuid

/** What a user does to assets: [field] of each becomes [value]. */
public enum class Change(
    internal val field: String,
    internal val value: Boolean,
) {
    FAVOURITE("favourite", true),
    UNFAVOURITE("favourite", false),
    ARCHIVE("archived", true),
    UNARCHIVE("archived", false),
    TRASH("trashed", true),
    RESTORE("trashed", false),
    ;

    /** The change as the command `POST /api/commands` takes. */
    internal fun command(assetIds: List<String>): JsonObject =
        buildJsonObject {
            when (this@Change) {
                FAVOURITE, UNFAVOURITE -> {
                    put("type", "setFavourite")
                    put("favourite", value)
                }

                ARCHIVE, UNARCHIVE -> {
                    put("type", "setArchived")
                    put("archived", value)
                }

                TRASH -> {
                    put("type", "trash")
                }

                RESTORE -> {
                    put("type", "restore")
                }
            }
            putJsonArray("assetIds") { assetIds.forEach { add(it) } }
        }
}

/** A change the server refused for good, or the phone could not keep. Its effect is undone. */
public class RefusedChange(
    public val change: Change,
    /** The server's code for the reason; null when the phone could not keep the change. */
    public val code: String?,
)

/** A change that waits for the server. */
internal class QueuedChange(
    val id: Long,
    /** Made with the change, so that every retry, also after a crash, carries the same and is applied once. */
    val commandId: String,
    val change: Change,
    val assetIds: List<String>,
)

/** The most assets the server takes in one command. */
private const val MAX_COMMAND_ASSETS = 1000

/** The changes on their way to the server, in the order they were made. */
internal class Changes(
    private val database: Database,
) {
    private var syncs = 0L

    init {
        // Syncs are counted anew by each process, and the first one reflects whatever was sent before it.
        database.write { it.execSQL("UPDATE changes SET sent_before_sync = 1 WHERE sent_before_sync IS NOT NULL") }
    }

    /** Numbers a sync that begins now; it brings every change the server took before. */
    @Synchronized
    fun beginSync(): Long = ++syncs

    /**
     * Shows [change] on the assets with these keys and queues it for the server, all or none. Assets that are so
     * already or left the library are left out, since the server refuses to restore what is not in the trash.
     * Says whether anything changed.
     */
    fun enqueue(
        change: Change,
        keys: LongArray,
    ): Boolean =
        database.write { connection ->
            val ids =
                connection.prepare("SELECT id FROM assets WHERE key = ? AND ${change.field} <> ?").use { find ->
                    keys.distinct().mapNotNull { key ->
                        find.reset()
                        if (find.bind(key, change.value).step()) find.getText(0) else null
                    }
                }
            ids.chunked(MAX_COMMAND_ASSETS).forEach { insert(connection, change, it) }
            apply(connection, ids)
            ids.isNotEmpty()
        }

    private fun insert(
        connection: SQLiteConnection,
        change: Change,
        ids: List<String>,
    ) {
        connection.run(
            "INSERT INTO changes (command_id, field, value) VALUES (?, ?, ?)",
            @OptIn(ExperimentalUuidApi::class) Uuid.generateV7().toString(),
            change.field,
            change.value,
        )
        val queued = connection.query("SELECT last_insert_rowid()") { it.getLong(0) }.single()
        connection.prepare("INSERT INTO change_assets (asset_id, change_id) VALUES (?, ?)").use { insert ->
            ids.forEach { insert.again(it, queued) }
        }
    }

    /** The oldest change the server does not have. */
    fun next(): QueuedChange? =
        database.look { connection ->
            connection
                .query(
                    "SELECT id, command_id, field, value FROM changes WHERE sent_before_sync IS NULL ORDER BY id LIMIT 1",
                ) { row ->
                    val id = row.getLong(0)
                    val field = row.getText(2)
                    val value = row.getLong(3) == 1L
                    QueuedChange(
                        id,
                        row.getText(1),
                        Change.entries.first { it.field == field && it.value == value },
                        assetsOf(connection, id),
                    )
                }.firstOrNull()
        }

    /** How many changes the server does not have yet. */
    fun waiting(): Int =
        database.look {
            it
                .query("SELECT count(*) FROM changes WHERE sent_before_sync IS NULL") { row -> row.getLong(0).toInt() }
                .single()
        }

    /**
     * The server took the change. It stays on top of what the server sent until a sync that begins after this brings
     * it, so that a page on its way does not show the old state again.
     */
    @Synchronized
    fun sent(id: Long) =
        database.write { it.run("UPDATE changes SET sent_before_sync = ? WHERE id = ?", syncs + 1, id) }

    /** Undoes a change the server refused. The changes after it keep their effect. */
    fun refused(id: Long) = database.write { drop(it, listOf(id)) }
}

private fun assetsOf(
    connection: SQLiteConnection,
    change: Long,
) = connection.query("SELECT asset_id FROM change_assets WHERE change_id = ?", change) { it.getText(0) }

private fun drop(
    connection: SQLiteConnection,
    changes: List<Long>,
) {
    val assets = changes.flatMapTo(HashSet()) { assetsOf(connection, it) }
    changes.forEach { connection.run("DELETE FROM changes WHERE id = ?", it) }
    apply(connection, assets)
}

/** Drops the changes that sync number [sync] has brought; says whether there were any. */
internal fun forgetSent(
    connection: SQLiteConnection,
    sync: Long,
): Boolean {
    val brought = connection.query("SELECT id FROM changes WHERE sent_before_sync <= ?", sync) { it.getLong(0) }
    drop(connection, brought)
    return brought.isNotEmpty()
}

private fun apply(
    connection: SQLiteConnection,
    assets: Collection<String>,
) = Overlay(connection).use { overlay -> assets.forEach(overlay::apply) }

/** Shows an asset as the server has it with the queued changes on top, the latest of each field. */
internal class Overlay(
    connection: SQLiteConnection,
) : AutoCloseable {
    private val statement =
        connection.prepare(
            "UPDATE assets SET " +
                listOf("favourite", "archived", "trashed").joinToString {
                    """
                    $it = coalesce(
                        (SELECT c.value FROM change_assets a JOIN changes c ON c.id = a.change_id
                         WHERE a.asset_id = assets.id AND c.field = '$it' ORDER BY c.id DESC LIMIT 1),
                        server_$it)
                    """
                } + " WHERE id = ?",
        )

    fun apply(assetId: String) = statement.again(assetId)

    override fun close() = statement.close()
}

/** Whether the server can take the change later as it is; anything else it refused for good. */
internal fun ApiException.passes(): Boolean =
    when (this) {
        is ApiException.Unreachable -> true

        is ApiException.Refused -> status >= 500 || status == 429 || code == "unauthenticated"

        // Not an answer of an Elea server but, say, of a hotel's Wi-Fi, so it says nothing about the change.
        is ApiException.Unexpected -> true
    }
