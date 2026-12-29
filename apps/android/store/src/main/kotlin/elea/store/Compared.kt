package elea.store

import androidx.sqlite.SQLiteConnection
import kotlinx.serialization.Serializable

/** Photos given by their keys, wherever they come from. */
public class Compared(
    /** Those the store still shows, in the order they were asked for. */
    public val timeline: Timeline,
    /** The new keys of those that stand under another one than they were asked for by. */
    public val names: Map<Long, Long>,
)

/** An item of `GET /api/assets/{id}/nearby`. */
@Serializable
internal class NearbyPhoto(
    val id: String,
)

/**
 * Reads the photos with these [keys], each once: assets outside the trash, files that are only on the phone and pictures
 * seen through an album.
 */
internal fun readCompared(
    connection: SQLiteConnection,
    keys: List<Long>,
): Compared {
    val rows = TimelineRows(keys.size)
    val names = HashMap<Long, Long>()
    val added = HashSet<Long>()
    val shared = sharedLibrary(connection)

    fun found(
        sql: String,
        vararg values: Any?,
    ) = connection.prepare(sql).use { row -> row.bind(*values).step().also { if (it) rows.add(row) } }

    fun find(key: Long): Boolean =
        if (key < ALBUM_KEYS) {
            found(KEPT_ASSET, shared, key) || found(phoneTimeline("f.key = ?", BY_KEY), key)
        } else {
            found(SEEN_ENTRY, key - ALBUM_KEYS)
        }

    fun add(key: Long): Boolean = key in added || find(key).also { if (it) added += key }
    for (key in keys) {
        if (add(key)) continue
        val now = successorOf(connection, key) ?: continue
        if (add(now)) names[key] = now
    }
    return Compared(rows.ranked(entries = null), names)
}

private val KEPT_ASSET = "SELECT ${timelineColumns()} FROM assets a WHERE a.key = ?2 AND a.trashed = 0"

private val SEEN_ENTRY =
    "SELECT $SEEN_COLUMNS FROM online_entries o WHERE o.number = ? AND ${seenThrough("o.album_id")}"

/** The asset a picture seen through an album has become in a library of the user, or what [phoneSuccessor] finds. */
private fun successorOf(
    connection: SQLiteConnection,
    key: Long,
): Long? =
    if (key < ALBUM_KEYS) {
        phoneSuccessor(connection, key)
    } else {
        connection
            .query(
                "SELECT a.key FROM online_entries o JOIN assets a ON a.id = o.asset_id WHERE o.number = ?",
                key - ALBUM_KEYS,
            ) { it.getLong(0) }
            .firstOrNull()
    }

/** The keys of the assets with these [ids] in their order, without those the store does not have. */
internal fun keysOf(
    connection: SQLiteConnection,
    ids: List<String>,
): List<Long> =
    connection.query(
        "SELECT a.key FROM json_each(?) j JOIN assets a ON a.id = j.value ORDER BY j.key",
        jsonOf(ids),
    ) { it.getLong(0) }
