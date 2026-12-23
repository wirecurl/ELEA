package elea.store

import androidx.sqlite.SQLiteConnection

/** One of the user's albums, as a list of them shows it. */
public data class Album(
    val id: String,
    val name: String,
    /** How many photos and videos the user sees in it. */
    val count: Int,
    /** The one added last; null when the album is empty. */
    val cover: Cover?,
)

/** The photo that stands for an album, a place or a memory. */
public class Cover(
    public val key: Long,
    /** The bytes of its placeholder; null until the server has made its thumbnail. */
    public val thumbhash: ByteArray?,
    /** Changes whenever the server renders it anew, or the file on the phone is edited. */
    public val version: Int = versionOf(thumbhash ?: ByteArray(0)),
) {
    override fun equals(other: Any?): Boolean = other is Cover && other.key == key && other.version == version

    override fun hashCode(): Int = 31 * key.hashCode() + version
}

/**
 * The albums as `id`, `name` and `created_at`: those the server has and those queued changes make, under their latest
 * name, without those they delete.
 */
private const val ALBUMS =
    """
    SELECT id, created_at, ifnull(
        (SELECT c.name FROM changes c WHERE c.album_id = al.id AND c.name IS NOT NULL ORDER BY c.id DESC LIMIT 1),
        al.name) AS name
    FROM (
        SELECT id, name, created_at FROM albums
        UNION ALL
        SELECT c.album_id, c.name, c.made_at FROM changes c
        WHERE c.field = 'album' AND c.value = 1 AND c.album_id NOT IN (SELECT id FROM albums)
    ) al
    WHERE al.id NOT IN (SELECT c.album_id FROM changes c WHERE c.field = 'album' AND c.value = 0)
    """

/** Whether the last queued change to the entry of [asset] in [album] puts it there; null without one. */
private fun queuedEntry(
    album: String,
    asset: String,
) = """
    (SELECT last.value FROM change_assets its JOIN changes last ON last.id = its.change_id
     WHERE its.asset_id = $asset AND last.album_id = $album AND last.field = 'album_entry'
     ORDER BY last.id DESC LIMIT 1)
    """

/**
 * The entries of [album], an SQL expression, as `asset_id` and `added_at`: those the server has and those queued changes
 * add, without those they take out. Their assets may be in the trash or not in the store.
 */
private fun entries(album: String) =
    """
    SELECT e.asset_id, e.added_at FROM album_assets e
    WHERE e.album_id = $album AND ifnull(${queuedEntry(album, "e.asset_id")}, 1) = 1
    UNION ALL
    SELECT q.asset_id, max(c.made_at) FROM changes c JOIN change_assets q ON q.change_id = c.id
    WHERE c.album_id = $album AND c.field = 'album_entry' AND ${queuedEntry(album, "q.asset_id")} = 1
        AND NOT EXISTS (SELECT 1 FROM album_assets e WHERE e.album_id = $album AND e.asset_id = q.asset_id)
    GROUP BY q.asset_id
    """

/** The ids of the assets in [album], an SQL expression. */
internal fun entryIds(album: String) = "SELECT asset_id FROM (${entries(album)})"

/** What the album is called now; null when the user has no such album. */
internal fun readAlbumName(
    connection: SQLiteConnection,
    album: String,
): String? = connection.query("SELECT name FROM ($ALBUMS) WHERE id = ?", album) { it.getText(0) }.firstOrNull()

/** The user's albums, the newest first. */
internal fun readAlbums(connection: SQLiteConnection): List<Album> =
    connection
        .prepare(
            """
            SELECT a.key, a.thumbhash, count(*) OVER () FROM (${entries("?1")}) e JOIN assets a ON a.id = e.asset_id
            WHERE a.trashed = 0 ORDER BY e.added_at DESC, e.asset_id DESC LIMIT 1
            """,
        ).use { last ->
            connection.query("SELECT id, name FROM ($ALBUMS) ORDER BY created_at DESC, id DESC") { album ->
                last.reset()
                val holds = last.bind(album.getText(0)).step()
                Album(
                    id = album.getText(0),
                    name = album.getText(1),
                    count = if (holds) last.getLong(2).toInt() else 0,
                    cover = if (holds) Cover(last.getLong(0), if (last.isNull(1)) null else last.getBlob(1)) else null,
                )
            }
        }
