package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement
import kotlinx.serialization.Serializable

/** What a user is in an album. */
public enum class AlbumRole(
    internal val text: String,
) {
    /** Made it: names, shares and deletes it, and takes any photo out. */
    OWNER("owner"),

    /** Adds photos and takes out those they added. */
    CONTRIBUTOR("contributor"),
    VIEWER("viewer"),
}

/** What an album shared with others says about a photo in it. */
public data class AlbumEntry(
    /** The name of who added it; null if that was the user, or nobody has told. */
    val addedBy: String?,
    val canRemove: Boolean,
    /** Whether the file may leave the album, which is always so for what is in a library of the user. */
    val canSave: Boolean,
)

/** A photo or video somebody else shows the user through an album, with all the user may know of it. */
public data class SharedPicture(
    val key: Long,
    val isVideo: Boolean,
    /** The wall clock where it was taken, in milliseconds as if it were UTC; null when nobody knows. */
    val takenAt: Long?,
    val width: Int?,
    val height: Int?,
    val durationMs: Long?,
    val entry: AlbumEntry,
)

/** `GET /api/albums`. */
@Serializable
internal class ToldAlbum(
    val id: String,
    val name: String,
    @Serializable(InstantText::class) val createdAt: Long,
    val assetCount: Int,
    val coverAssetId: String? = null,
    @Serializable(Base64Text::class) val coverThumbhash: ByteArray? = null,
    val coverInLibrary: Boolean,
    val coverChosen: Boolean,
    val owner: User,
    val role: String,
    val memberCount: Int,
    val smart: Boolean,
    val criteriaGone: Boolean,
    /** The album is told with every change up to this number and none after it, as all of one list are. */
    val asOf: Long? = null,
)

/** `GET /api/albums/{id}/assets`. */
@Serializable
internal class ToldEntries(
    val items: List<Item>,
    val hasMore: Boolean,
) {
    @Serializable
    class Item(
        val asset: Shown,
        val addedBy: User,
        val canRemove: Boolean,
    )

    /** One in a library of the user has its own [id], and the sync tells the rest; any other has a [picture]. */
    @Serializable
    class Shown(
        val source: String,
        val id: String? = null,
        val picture: Picture? = null,
        val canDownload: Boolean = false,
    )

    @Serializable
    class Picture(
        val id: String,
        val kind: String,
        @Serializable(WallClockText::class) val capturedLocal: Long? = null,
        val width: Int? = null,
        val height: Int? = null,
        val durationMs: Long? = null,
        val livePhoto: Boolean,
        @Serializable(Base64Text::class) val thumbhash: ByteArray? = null,
    )
}

/** Entries per request, the most the server gives. */
internal const val ENTRY_PAGE = 500

/** The keys from here on are those of pictures seen through an album; no asset and no file ever gets one of them. */
internal const val ALBUM_KEYS = 1L shl 62

/** How long an album nobody opens is taken to be as it was read, unless the list of albums tells otherwise. */
private const val READ_KEEPS = DAY

/** The key of an entry `o`, in SQL. */
internal const val ENTRY_KEY = "o.number + $ALBUM_KEYS"

/** The condition for an album `l` of the list to hold more than the sync brings. */
internal const val BEYOND_SYNC = "(l.role <> 'owner' OR l.smart = 1 OR l.members > 0)"

/** The condition for an entry `o` to be one the user sees through [album], an SQL expression, alone. */
internal fun seenThrough(album: String) =
    """
    o.album_id = $album AND o.listed = 1 AND o.in_library = 0 AND NOT EXISTS (SELECT 1 FROM assets s WHERE s.id = o.asset_id)
    AND ifnull(${queuedEntry(album, "o.asset_id")}, 1) = 1
    """

/** What [TimelineRows] reads of an entry `o` the user sees through its album alone, with the [ENTRY_COLUMNS]. */
internal const val SEEN_COLUMNS =
    """
    $ENTRY_KEY, o.taken_at, o.width, o.height, o.is_video * ${Timeline.VIDEO} + o.live * ${Timeline.LIVE},
    ifnull(o.duration_ms, -1), o.thumbhash, -1, 1, o.added_by, o.can_remove, o.can_save
    """

/** What an asset's own entry `o` says of it in the album `l`, if both are there. */
internal const val ENTRY_COLUMNS = "o.added_by, iif(l.role = 'owner', l.smart = 0, ifnull(o.can_remove, 1)), 1"

/** Reads the [ENTRY_COLUMNS] of a [row], which has them from [first] on. */
internal fun entryOf(
    row: SQLiteStatement,
    first: Int,
) = AlbumEntry(
    addedBy = row.textOrNull(first),
    canRemove = row.getLong(first + 1) == 1L,
    canSave = row.getLong(first + 2) == 1L,
)

/** Whether the server has to be asked for what is in the [album], since the sync does not bring all of it. */
internal fun isBeyondSync(
    connection: SQLiteConnection,
    album: String,
): Boolean = connection.query("SELECT 1 FROM online_albums l WHERE l.id = ? AND $BEYOND_SYNC", album) { }.isNotEmpty()

/** The albums to read again: those read before that changed since, or were read too long before [now]. */
internal fun outdatedAlbums(
    connection: SQLiteConnection,
    now: Long,
): List<String> =
    connection.query(
        "SELECT l.id FROM online_albums l WHERE read_at IS NOT NULL AND (stale > 0 OR read_at < ?) AND $BEYOND_SYNC",
        now - READ_KEEPS,
    ) { it.getText(0) }

/** The albums whose photos the user changed, which the server has heard of but may not have told back yet. */
internal fun albumsWithSentEntries(connection: SQLiteConnection): List<String> =
    connection.query(
        """
        SELECT DISTINCT l.id FROM online_albums l JOIN changes c ON c.album_id = l.id
        WHERE c.field = '${Field.ALBUM_ENTRY.text}' AND c.sent_before_sync IS NOT NULL AND $BEYOND_SYNC
        """,
    ) { it.getText(0) }

/** What keeping something the server told changed. */
internal data class Kept(
    val changed: Boolean,
    /** Pictures of others may be gone, and with them the right to keep their files. */
    val removed: Boolean,
)

/**
 * Has the count told of an album that was not read follow what [send] does to the entries of the [change], as the list
 * is from before. By the [seq] of the change it may say otherwise; then what is counted here from now on was among the
 * others. Of an album that was read neither is shown, and that the next list tells another count has it read again.
 */
internal fun countingEntries(
    connection: SQLiteConnection,
    change: Long,
    seq: Long?,
    send: () -> Unit,
) {
    val sql = "SELECT album_id FROM changes WHERE id = ? AND field = '${Field.ALBUM_ENTRY.text}'"
    val album = connection.query(sql, change) { it.getText(0) }.firstOrNull() ?: return send()

    fun counted() = connection.query(COUNTED, album) { it.getLong(0) }.single()
    val before = counted()
    send()
    connection.run(
        """
        UPDATE online_albums SET count = iif(?3 <= as_of, count, max(count + ?2, 0)),
            others = iif(?3 <= others_as_of, others - ?2, others)
        WHERE id = ?1 AND read_at IS NULL
        """,
        album,
        counted() - before,
        seq,
    )
}

/** What counting the photos of others came to. */
internal class Recounted(
    /** Whether an album shows another count for it. */
    val changed: Boolean,
    /** Whether the sync had outrun the list, which then cannot have told of what the user did in between. */
    val isOutrun: Boolean,
)

/**
 * To be called once the sync brought everything up to [seq]: what the list counts beyond the assets known here is what
 * others have in the albums. That stays so whatever becomes of the user's own, until the next list.
 */
internal fun countOthers(
    connection: SQLiteConnection,
    seq: Long,
): Recounted {
    // The list is asked for before the sync, so the server went back to a backup. Its next list is to count again.
    connection.run("UPDATE online_albums SET as_of = NULL, others = NULL, others_as_of = NULL WHERE as_of > ?", seq)
    var changed = changed(connection)
    connection.run("UPDATE changes SET seq = NULL WHERE seq > ?", seq)
    var isOutrun = false
    connection
        .query(
            """
            SELECT id, count, others, as_of FROM online_albums l
            WHERE as_of IS NOT NULL AND others_as_of IS NOT as_of AND read_at IS NULL AND $BEYOND_SYNC
            """,
        ) {
            isOutrun = isOutrun || it.getLong(3) < seq
            Triple(it.getText(0), it.getLong(1), if (it.isNull(2)) null else it.getLong(2))
        }.forEach { (album, count, before) ->
            val others = count - connection.query(COUNTED, album) { it.getLong(0) }.single()
            connection.run("UPDATE online_albums SET others = ?, others_as_of = as_of WHERE id = ?", others, album)
            changed = changed || (before != null && before != others)
        }
    return Recounted(changed, isOutrun)
}

/**
 * Replaces the list of albums by the one sync number [sync] was [told]. What is in an album that is gone goes with it. A
 * list from before the one that is kept changes nothing.
 */
internal fun keepAlbums(
    connection: SQLiteConnection,
    told: List<ToldAlbum>,
    userId: String,
    sync: Long,
): Kept {
    val asOf = told.firstOrNull()?.asOf
    val isOlder = connection.query("SELECT ifnull(? < max(as_of), 0) FROM online_albums", asOf) { it.getLong(0) == 1L }
    if (isOlder.single()) return Kept(changed = false, removed = false)
    val letGo = ToldList.ALBUMS.letGo(connection, sync)
    val ids = jsonOf(told.map { it.id })
    connection.run("DELETE FROM online_albums WHERE id NOT IN (SELECT value FROM json_each(?))", ids)
    val removed = changed(connection)
    var changed = removed
    // An older list may not know of what [countingEntries] counted.
    val count =
        """
        iif(read_at IS NULL AND EXISTS (
            SELECT 1 FROM changes c WHERE c.album_id = excluded.id AND c.field = '${Field.ALBUM_ENTRY.text}'
                AND ifnull(c.seq > ?15, c.sent_before_sync > ?14)
        ), count, excluded.count)
        """
    connection
        .prepare(
            """
            INSERT INTO online_albums (id, name, created_at, role, owner, members, smart, criteria_gone, count,
                cover_asset_id, cover_thumbhash, cover_in_library, cover_chosen)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT (id) DO UPDATE SET name = excluded.name, created_at = excluded.created_at,
                role = excluded.role, owner = excluded.owner, members = excluded.members, smart = excluded.smart,
                criteria_gone = excluded.criteria_gone, count = $count,
                cover_asset_id = excluded.cover_asset_id, cover_thumbhash = excluded.cover_thumbhash,
                cover_in_library = excluded.cover_in_library, cover_chosen = excluded.cover_chosen, stale = stale + 1
            WHERE (name, created_at, role, owner, members, smart, criteria_gone, count, cover_asset_id,
                cover_thumbhash, cover_in_library, cover_chosen)
                IS NOT (excluded.name, excluded.created_at, excluded.role, excluded.owner, excluded.members,
                excluded.smart, excluded.criteria_gone, $count, excluded.cover_asset_id,
                excluded.cover_thumbhash, excluded.cover_in_library, excluded.cover_chosen)
            """,
        ).use { put ->
            told.forEach {
                put.again(
                    it.id,
                    it.name,
                    it.createdAt,
                    if (it.owner.id == userId) AlbumRole.OWNER.text else it.role,
                    it.owner.name,
                    it.memberCount,
                    it.smart,
                    it.criteriaGone,
                    it.assetCount,
                    it.coverAssetId,
                    it.coverThumbhash,
                    it.coverInLibrary,
                    it.coverChosen,
                    sync,
                    asOf,
                )
                changed = changed(connection) || changed
            }
        }
    connection.run("UPDATE online_albums SET as_of = ?", asOf)
    if (asOf == null) {
        connection.run("UPDATE online_albums SET others = NULL, others_as_of = NULL WHERE others IS NOT NULL")
        changed = changed(connection) || changed
    }
    val left = droppedWithTheLast(connection)
    if (changed) keepCovers(connection)
    return Kept(changed || left || letGo, removed || left || (changed && droppedCovers(connection)))
}

/** Forgets what others added to an album in which nobody is left who could have, so the sync brings all of it again. */
private fun droppedWithTheLast(connection: SQLiteConnection): Boolean {
    connection.run(
        """
        DELETE FROM online_entries
        WHERE listed = 1 AND album_id IN (SELECT l.id FROM online_albums l WHERE NOT $BEYOND_SYNC)
        """,
    )
    val dropped = changed(connection)
    // Shared again, it has to be read anew.
    connection.run(
        "UPDATE online_albums AS l SET read_at = NULL, others = NULL, others_as_of = NULL WHERE NOT $BEYOND_SYNC",
    )
    return dropped
}

/** Gives the covers a key that are seen through their album alone and that were not read with it. */
private fun keepCovers(connection: SQLiteConnection) {
    connection.run(
        """
        INSERT INTO online_entries (album_id, asset_id, listed, in_library, thumbhash)
        SELECT id, cover_asset_id, 0, 0, cover_thumbhash FROM online_albums
        WHERE cover_asset_id IS NOT NULL AND cover_in_library = 0
        ON CONFLICT (album_id, asset_id) DO UPDATE SET thumbhash = excluded.thumbhash
        """,
    )
}

private fun droppedCovers(connection: SQLiteConnection): Boolean {
    connection.run(
        """
        DELETE FROM online_entries WHERE listed = 0 AND NOT EXISTS (
            SELECT 1 FROM online_albums l
            WHERE l.id = album_id AND l.cover_asset_id = asset_id AND l.cover_in_library = 0)
        """,
    )
    return changed(connection)
}

/** Whether the last statement changed any row. */
private fun changed(connection: SQLiteConnection) = connection.query("SELECT changes()") { it.getLong(0) }.single() > 0

/**
 * Begins to read what is in the [album], which has to come before the server is asked; null when the sync brings all of
 * it or the user has no such album.
 */
internal fun beginReading(
    connection: SQLiteConnection,
    album: String,
    userId: String,
): AlbumReading? =
    connection
        .query("SELECT l.stale FROM online_albums l WHERE l.id = ? AND $BEYOND_SYNC", album) {
            AlbumReading(album, userId, it.getLong(0))
        }.firstOrNull()

/**
 * Keeps what is in an album as it arrives, page by page. By [stale], how often the list had told of a change, it notices
 * whether that happens again meanwhile.
 */
internal class AlbumReading(
    private val album: String,
    private val userId: String,
    private val stale: Long,
) {
    private val seen = ArrayList<String>()

    /** That of the entry before, which one without a time follows. */
    private var takenAt: Long? = null

    /** Keeps a page; null when the album is no longer among those of the user. */
    fun keep(
        connection: SQLiteConnection,
        items: List<ToldEntries.Item>,
    ): Kept? {
        val made =
            connection
                .query("SELECT created_at FROM online_albums WHERE id = ?", album) { it.getLong(0) }
                .firstOrNull() ?: return null
        var changed = false
        connection
            .prepare(
                """
                INSERT INTO online_entries (album_id, asset_id, listed, in_library, added_by, can_remove, can_save,
                    is_video, taken_at, has_time, width, height, duration_ms, live, thumbhash)
                VALUES (?, ?, 1, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                ON CONFLICT (album_id, asset_id) DO UPDATE SET listed = 1, in_library = excluded.in_library,
                    added_by = excluded.added_by, can_remove = excluded.can_remove, can_save = excluded.can_save,
                    is_video = excluded.is_video, taken_at = excluded.taken_at, has_time = excluded.has_time,
                    width = excluded.width, height = excluded.height, duration_ms = excluded.duration_ms,
                    live = excluded.live, thumbhash = excluded.thumbhash
                WHERE (listed, in_library, added_by, can_remove, can_save, is_video, taken_at, has_time, width, height,
                    duration_ms, live, thumbhash)
                    IS NOT (1, excluded.in_library, excluded.added_by, excluded.can_remove, excluded.can_save,
                    excluded.is_video, excluded.taken_at, excluded.has_time, excluded.width, excluded.height,
                    excluded.duration_ms, excluded.live, excluded.thumbhash)
                """,
            ).use { put ->
                items.forEach { item ->
                    val picture = item.asset.picture
                    val id = picture?.id ?: item.asset.id ?: return@forEach
                    takenAt = picture?.capturedLocal ?: takenAt ?: made
                    put.again(
                        album,
                        id,
                        picture == null,
                        item.addedBy.name.takeIf { item.addedBy.id != userId },
                        item.canRemove,
                        picture == null || item.asset.canDownload,
                        picture?.kind == "video",
                        takenAt,
                        picture?.capturedLocal != null,
                        picture?.width,
                        picture?.height,
                        picture?.durationMs,
                        picture?.livePhoto == true,
                        picture?.thumbhash,
                    )
                    changed = changed(connection) || changed
                    seen += id
                }
            }
        return Kept(changed, removed = false)
    }

    /** After the last page: what none of them brought is gone. The album stays outdated if it changed meanwhile. */
    fun finish(
        connection: SQLiteConnection,
        now: Long,
    ): Kept {
        connection.run(
            """
            DELETE FROM online_entries
            WHERE album_id = ? AND listed = 1 AND asset_id NOT IN (SELECT value FROM json_each(?))
            """,
            album,
            jsonOf(seen),
        )
        val removed = changed(connection)
        val wasRead =
            connection
                .query("SELECT read_at IS NOT NULL FROM online_albums WHERE id = ?", album) { it.getLong(0) == 1L }
                .firstOrNull() != false
        connection.run("UPDATE online_albums SET read_at = ?, stale = stale <> ? WHERE id = ?", now, stale, album)
        // It may still be the cover of the album.
        if (removed) keepCovers(connection)
        return Kept(removed || !wasRead, removed)
    }
}

/**
 * Keeps in which order the assets with these [ids] came into the [album], the last one first, which nothing else tells
 * of what is there. Says whether that is news.
 */
internal fun keepAdded(
    connection: SQLiteConnection,
    album: String,
    ids: List<String>,
): Boolean {
    connection.run(
        """
        UPDATE online_entries SET added_place = told.key FROM json_each(?2) told
        WHERE album_id = ?1 AND asset_id = told.value AND added_place IS NOT told.key
        """,
        album,
        jsonOf(ids),
    )
    return changed(connection)
}

/** Forgets the [album], which the server says is not there for the user. */
internal fun forgetAlbum(
    connection: SQLiteConnection,
    album: String,
) = connection.run("DELETE FROM online_albums WHERE id = ?", album)

/** The ids of what is in the [album] and that the user sees through it alone. */
internal fun seenThroughIds(
    connection: SQLiteConnection,
    album: String,
): List<String> =
    connection.query("SELECT o.asset_id FROM online_entries o WHERE ${seenThrough("?1")}", album) { it.getText(0) }

/** The album and the id of the picture with this [key], which is seen through an album. */
internal fun albumPicture(
    connection: SQLiteConnection,
    key: Long,
): AlbumPicture? =
    if (key < ALBUM_KEYS) {
        null
    } else {
        connection
            .query(
                "SELECT album_id, asset_id, thumbhash FROM online_entries WHERE number = ? AND in_library = 0",
                key - ALBUM_KEYS,
            ) { AlbumPicture(it.getText(0), it.getText(1), if (it.isNull(2)) ByteArray(0) else it.getBlob(2)) }
            .firstOrNull()
    }

internal class AlbumPicture(
    val album: String,
    val asset: String,
    val thumbhash: ByteArray,
) {
    /** Below which the server has it; the routes of the libraries do not know it. */
    val path: String get() = "api/albums/$album/assets/$asset"
}

/** What the user may know of the picture with this [key]; null without one. */
internal fun readSharedPicture(
    connection: SQLiteConnection,
    key: Long,
): SharedPicture? =
    connection
        .query(
            """
            SELECT o.is_video, iif(o.has_time, o.taken_at, NULL), o.width, o.height, o.duration_ms, o.added_by,
                o.can_remove, o.can_save
            FROM online_entries o WHERE o.number = ? AND o.in_library = 0 AND o.listed = 1
            """,
            key - ALBUM_KEYS,
        ) {
            SharedPicture(
                key,
                isVideo = it.getLong(0) == 1L,
                takenAt = it.longOrNull(1),
                width = it.intOrNull(2),
                height = it.intOrNull(3),
                durationMs = it.longOrNull(4),
                entry = entryOf(it, 5),
            )
        }.firstOrNull()
