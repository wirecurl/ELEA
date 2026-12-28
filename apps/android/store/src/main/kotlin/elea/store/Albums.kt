package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement

/** An album of the user's or one shared with them, as a list of them shows it. */
public data class Album(
    val id: String,
    val name: String,
    /** How many photos and videos the user sees in it. */
    val count: Int,
    /**
     * The one its owner chose, else the one added last, or taken last where it fills itself; null when the album is
     * empty.
     */
    val cover: Cover?,
    val role: AlbumRole = AlbumRole.OWNER,
    /** The name of whose it is; null if that is the user. */
    val owner: String? = null,
    /** With how many people it is shared. */
    val members: Int = 0,
    /** It fills itself by criteria, so nobody puts anything into it or takes it out. */
    val isSmart: Boolean = false,
    /** Something in the criteria of the user's own smart album is gone. */
    val lacksCriteria: Boolean = false,
    /** Whether the phone knows what is in it; else that is still to be read from the server. */
    val isRead: Boolean = true,
    /** Whether the user chose the [cover]. */
    val isCoverChosen: Boolean = false,
    /** How this phone shows what is in it. */
    val order: AlbumOrder = AlbumOrder.OLDEST,
) {
    /** Whether the user can put photos into it. */
    val takesPhotos: Boolean get() = role != AlbumRole.VIEWER && !isSmart
}

/** What an album goes by. */
public enum class AlbumOrder(
    internal val text: String,
) {
    OLDEST("oldest"),
    NEWEST("newest"),

    /** What came into it last comes first; into one that fills itself, what came into the library last. */
    ADDED("added"),
}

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
 * name, without those they delete. An album of the user's that does not fill itself comes with the sync alone, which
 * tells best whether it is still there.
 */
private const val ALBUMS =
    """
    SELECT id, created_at, ifnull(
        (SELECT c.name FROM changes c WHERE c.album_id = al.id AND c.name IS NOT NULL ORDER BY c.id DESC LIMIT 1),
        al.name) AS name
    FROM (
        SELECT id, name, created_at FROM albums
        UNION ALL
        SELECT id, name, created_at FROM online_albums
        WHERE (role <> 'owner' OR smart = 1) AND id NOT IN (SELECT id FROM albums)
        UNION ALL
        SELECT c.album_id, c.name, c.made_at FROM changes c
        WHERE c.field = 'album' AND c.value = 1 AND c.album_id NOT IN (SELECT id FROM albums)
    ) al
    WHERE al.id NOT IN (SELECT c.album_id FROM changes c WHERE c.field = 'album' AND c.value = 0)
    """

/**
 * Whether the last queued change to the entry of [asset] in [album] puts it there, only of those the server has if it
 * [isSent]; null without one.
 */
internal fun queuedEntry(
    album: String,
    asset: String,
    isSent: Boolean = false,
) = """
    (SELECT last.value FROM change_assets its JOIN changes last ON last.id = its.change_id
     WHERE its.asset_id = $asset AND last.album_id = $album AND last.field = 'album_entry'
        ${if (isSent) "AND last.sent_before_sync IS NOT NULL" else ""}
     ORDER BY last.id DESC LIMIT 1)
    """

/** How many of the user's own assets the server counts in the album `?1`, as far as is known here. */
internal val COUNTED =
    """
    SELECT count(*) FROM assets a WHERE a.server_trashed = 0 AND a.id IN (
        SELECT e.asset_id FROM album_assets e WHERE e.album_id = ?1
        UNION
        SELECT o.asset_id FROM online_entries o WHERE ${told("?1")}
        UNION
        SELECT q.asset_id FROM changes c JOIN change_assets q ON q.change_id = c.id
        WHERE c.album_id = ?1 AND c.field = 'album_entry' AND c.sent_before_sync IS NOT NULL
    ) AND ifnull(${queuedEntry("?1", "a.id", isSent = true)}, 1) = 1
    """

/** The condition for an entry `o` to be in [album], an SQL expression, which the sync does not bring. */
private fun told(album: String) =
    "o.album_id = $album AND o.listed = 1 AND NOT EXISTS (SELECT 1 FROM albums own WHERE own.id = $album)"

/**
 * The entries of [album], an SQL expression, as `asset_id` and `added_at`: those the server has and those queued changes
 * add, without those they take out. Their assets may be in the trash or not in the store. When something came into an
 * album of somebody else is not known.
 */
internal fun entries(album: String) =
    """
    SELECT e.asset_id, e.added_at FROM album_assets e
    WHERE e.album_id = $album AND ${isKept(album, "e.asset_id")}
    UNION ALL
    SELECT o.asset_id, 0 FROM online_entries o
    WHERE ${told(album)} AND ${isKept(album, "o.asset_id")}
    UNION ALL
    SELECT q.asset_id, max(c.made_at) FROM changes c JOIN change_assets q ON q.change_id = c.id
    WHERE c.album_id = $album AND c.field = 'album_entry' AND ${queuedEntry(album, "q.asset_id")} = 1
        AND NOT EXISTS (SELECT 1 FROM album_assets e WHERE e.album_id = $album AND e.asset_id = q.asset_id)
        AND NOT EXISTS (SELECT 1 FROM online_entries o WHERE ${told(album)} AND o.asset_id = q.asset_id)
    GROUP BY q.asset_id
    """

/** The ids of the assets in [album], an SQL expression. */
internal fun entryIds(album: String) = "SELECT asset_id FROM (${entries(album)})"

/** The condition for the entry of [asset] in [album] not to be taken out by a queued change. */
private fun isKept(
    album: String,
    asset: String,
) = "ifnull(${queuedEntry(album, asset)}, 1) = 1"

/** The id of what has this [key] and is in the [album]; null when it is not. */
internal fun entryId(
    connection: SQLiteConnection,
    album: String,
    key: Long,
): String? {
    val seen = albumPicture(connection, key)
    if (seen != null) return seen.asset.takeIf { seen.album == album && it in seenThroughIds(connection, album) }
    val sql = "SELECT id FROM assets WHERE key = ?1 AND trashed = 0 AND id IN (${entryIds("?2")})"
    return connection.query(sql, key, album) { it.getText(0) }.firstOrNull()
}

/** The id of the asset the user chose to stand for the [album], here or anywhere; null when the server picks one. */
internal fun chosenCover(
    connection: SQLiteConnection,
    album: String,
): String? {
    val queued =
        connection.query(
            """
            SELECT i.asset_id FROM changes c LEFT JOIN change_assets i ON i.change_id = c.id
            WHERE c.album_id = ? AND c.field = '${Field.ALBUM_COVER.text}' ORDER BY c.id DESC LIMIT 1
            """,
            album,
        ) { it.textOrNull(0) }
    if (queued.isNotEmpty()) return queued.single()
    val told = "SELECT cover_asset_id FROM online_albums WHERE id = ? AND cover_chosen = 1"
    return connection.query(told, album) { it.textOrNull(0) }.firstOrNull()
}

/** Has this phone show the [album] in another [order]. */
internal fun keepOrder(
    connection: SQLiteConnection,
    album: String,
    order: AlbumOrder,
) = connection.run("INSERT OR REPLACE INTO album_orders (album_id, shown_by) VALUES (?, ?)", album, order.text)

/** What the album is called now; null when the user has no such album. */
internal fun readAlbumName(
    connection: SQLiteConnection,
    album: String,
): String? = connection.query("SELECT name FROM ($ALBUMS) WHERE id = ?", album) { it.getText(0) }.firstOrNull()

/** The user's albums and those shared with them, the newest first. */
internal fun readAlbums(connection: SQLiteConnection): List<Album> =
    AlbumRows(connection).use { rows ->
        connection.query(
            """
            SELECT al.id, al.name, l.role, l.owner, ifnull(l.members, 0), ifnull(l.smart, 0),
                ifnull(l.criteria_gone, 0), l.read_at IS NOT NULL OR l.id IS NULL OR NOT $BEYOND_SYNC, l.count,
                l.cover_in_library, l.cover_thumbhash,
                (SELECT a.key FROM assets a WHERE a.id = l.cover_asset_id AND a.trashed = 0),
                (SELECT $ENTRY_KEY FROM online_entries o WHERE o.album_id = l.id AND o.asset_id = l.cover_asset_id),
                EXISTS (SELECT 1 FROM albums own WHERE own.id = al.id),
                (SELECT s.shown_by FROM album_orders s WHERE s.album_id = al.id), ifnull(l.cover_chosen, 0), l.others
            FROM ($ALBUMS) al LEFT JOIN online_albums l ON l.id = al.id ORDER BY al.created_at DESC, al.id DESC
            """,
            row = rows::album,
        )
    }

/** Counts what is in albums and finds what stands for them. */
private class AlbumRows(
    private val connection: SQLiteConnection,
) : AutoCloseable {
    /** The one added last of those in the user's libraries, with how many there are. */
    private val last =
        connection.prepare(
            """
            SELECT a.key, a.thumbhash, count(*) OVER () FROM (${entries("?1")}) e JOIN assets a ON a.id = e.asset_id
            WHERE a.trashed = 0 ORDER BY e.added_at DESC, e.asset_id DESC LIMIT 1
            """,
        )
    private val shared =
        connection.prepare("SELECT count(*) FROM online_entries o WHERE ${seenThrough("?1")}")

    private val counted = connection.prepare(COUNTED)

    /** Whether something is on its way into the album, which was then added last. */
    private val adds =
        connection.prepare(
            "SELECT count(*) FROM changes WHERE album_id = ?1 AND field = '${Field.ALBUM_ENTRY.text}' AND value = 1",
        )

    /** What stands for the asset `?2` as long as the album `?1` shows it, which the server knows best while it is not read. */
    private val chosen =
        connection.prepare(
            """
            SELECT a.key, a.thumbhash FROM assets a WHERE a.id = ?2 AND a.trashed = 0 AND ${isKept("?1", "?2")}
            UNION ALL
            SELECT $ENTRY_KEY, o.thumbhash FROM online_entries o
            WHERE o.album_id = ?1 AND o.asset_id = ?2 AND o.in_library = 0 AND ${isKept("?1", "?2")}
                AND NOT EXISTS (SELECT 1 FROM assets a WHERE a.id = ?2)
            """,
        )

    private fun chosenCover(album: String): Cover? {
        val asset = chosenCover(connection, album) ?: return null
        chosen.reset()
        return if (chosen.bind(album, asset).step()) chosen.cover() else null
    }

    private fun SQLiteStatement.cover() = Cover(getLong(0), if (isNull(1)) null else getBlob(1))

    private fun SQLiteStatement.count(album: String): Int {
        reset()
        bind(album).step()
        return getLong(0).toInt()
    }

    fun album(row: SQLiteStatement): Album {
        val id = row.getText(0)
        val role = AlbumRole.entries.firstOrNull { it.text == row.textOrNull(2) }
        val isRead = row.getLong(7) == 1L
        last.reset()
        val holds = last.bind(id).step()
        val own = if (holds) last.getLong(2).toInt() else 0
        val others =
            when {
                isRead -> shared.count(id)

                // As many as the server says it has beside those known here.
                row.isNull(16) -> (row.getLong(8).toInt() - counted.count(id)).coerceAtLeast(0)

                else -> row.getLong(16).toInt().coerceAtLeast(0)
            }
        val isMirrored = row.getLong(13) == 1L
        val chosen = chosenCover(id)
        val told = toldCover(row, isMirrored)
        return Album(
            id = id,
            name = row.getText(1),
            count = own + others,
            cover =
                when {
                    chosen != null -> chosen
                    told != null && (!holds || adds.count(id) == 0) -> told
                    holds -> last.cover()
                    else -> null
                },
            role = role ?: if (row.isNull(2)) AlbumRole.OWNER else AlbumRole.VIEWER,
            owner = row.textOrNull(3).takeIf { role != AlbumRole.OWNER },
            members = row.getLong(4).toInt(),
            isSmart = row.getLong(5) == 1L,
            lacksCriteria = row.getLong(6) == 1L,
            isRead = isRead,
            isCoverChosen = chosen != null,
            order = AlbumOrder.entries.firstOrNull { it.text == row.textOrNull(14) } ?: AlbumOrder.OLDEST,
        )
    }

    /**
     * The cover the server picked, unless the sync knows it better, as it does what is in the user's own libraries. One
     * that was chosen is [chosenCover], or no longer the cover.
     */
    private fun toldCover(
        row: SQLiteStatement,
        isMirrored: Boolean,
    ): Cover? {
        if (row.isNull(9) || row.getLong(15) == 1L) return null
        val isInLibrary = row.getLong(9) == 1L
        if (isInLibrary && isMirrored) return null
        val key = row.longOrNull(if (isInLibrary) 11 else 12) ?: return null
        return Cover(key, if (row.isNull(10)) null else row.getBlob(10))
    }

    override fun close() = listOf(last, shared, counted, adds, chosen).forEach { it.close() }
}
