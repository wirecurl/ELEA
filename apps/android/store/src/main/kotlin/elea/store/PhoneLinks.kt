package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement

/** Joins the files of the phone with the assets a page brings, by content. */
internal class PhoneLinks(
    private val connection: SQLiteConnection,
) : AutoCloseable {
    private val waiting =
        connection.prepare(
            "SELECT key FROM phone_files WHERE sha256 = ? AND asset_key IS NULL ORDER BY key DESC LIMIT 1",
        )
    private val known = connection.prepare("SELECT 1 FROM assets WHERE id = ?")
    private val lost =
        connection.prepare(
            """
            SELECT key FROM phone_files WHERE asset_key = ?1
                AND sha256 NOT IN (SELECT sha256 FROM resources WHERE asset_key = ?1)
            """,
        )
    private val link =
        connection.prepare("UPDATE phone_files SET asset_key = ? WHERE sha256 = ? AND asset_key IS NULL")
    private var next = connection.query("SELECT max(0, ifnull(max(key), 0)) FROM assets") { it.getLong(0) }.single()

    /** The key [asset] gets if it is new: that of the file it was made from, so that whatever shows the file stays. */
    fun keyFor(asset: SyncPage.Asset): Long {
        val files = asset.resources.sortedBy { it.id != asset.primaryResourceId }
        val waiting = files.firstNotNullOfOrNull { waiting.find(it.sha256) }
        return if (waiting != null && known.find(asset.id) == null) waiting else ++next
    }

    /** To be called once the resources of [asset] are written. */
    fun link(
        key: Long,
        asset: SyncPage.Asset,
    ) {
        lost.reset()
        lost.bind(key)
        val left = buildList { while (lost.step()) add(lost.getLong(0)) }
        left.forEach { connection.detach(it) }
        asset.resources.forEach { link.again(key, it.sha256) }
        if (left.isNotEmpty()) findAssets(connection)
    }

    override fun close() = listOf(waiting, known, lost, link).forEach { it.close() }
}

/** Makes a file an entry of its own again, under a new key if the asset has its old one, and returns its key. */
internal fun SQLiteConnection.detach(file: Long): Long {
    val taken = query("SELECT 1 FROM assets WHERE key = ?", file) {}.isNotEmpty()
    val key = if (taken) newFileKey(this) else file
    run(
        "UPDATE phone_files SET asset_key = NULL, key = ?, at_server = ${AtServer.UNKNOWN} WHERE key = ?",
        key,
        file,
    )
    return key
}

/** Deletes the assets that meet a [condition]. Their files are no entries of their own yet: the user may hide them. */
internal fun SQLiteConnection.deleteAssets(
    condition: String,
    vararg values: Any?,
) {
    run(
        """
        UPDATE phone_files SET at_server = ${AtServer.ASKING}
        WHERE asset_key IN (SELECT key FROM assets WHERE $condition)
        """,
        *values,
    )
    run("DELETE FROM assets WHERE $condition", *values)
}

/** A key no file and no asset has. */
internal fun newFileKey(connection: SQLiteConnection): Long =
    connection
        .query(
            """
            SELECT min(0, ifnull((SELECT min(key) FROM phone_files), 0), ifnull((SELECT min(key) FROM assets), 0))
            """,
        ) { it.getLong(0) }
        .single() - 1

/** Joins files that have no asset with one that has their content, such as the copy in the other library. */
internal fun findAssets(connection: SQLiteConnection) =
    connection.run(
        """
        UPDATE phone_files SET asset_key = r.asset_key FROM resources r
        WHERE phone_files.asset_key IS NULL AND phone_files.sha256 = r.sha256
        """,
    )

private fun SQLiteStatement.find(value: Any): Long? {
    reset()
    bind(value)
    return if (step()) getLong(0) else null
}

/** What is known of whether the server has a file that is no asset the user sees, in `at_server`. */
internal object AtServer {
    const val UNKNOWN = 0

    /** It said that it does not. */
    const val NO = 1

    /** The file is an entry only once the server said that it does not: its asset has just disappeared. */
    const val ASKING = 2

    /** The user hides it. */
    const val HIDDEN = 3
}

private const val MOUNTED = "f.volume IN (SELECT name FROM phone_volumes WHERE mounted = 1)"

/** Whether something of the server's has the same size as `f`, so that only its content can tell them apart. */
private const val SAME_SIZE = "EXISTS (SELECT 1 FROM resources r WHERE r.size = f.size)"

/**
 * The files that are entries of their own, with [timelineColumns]. A RAW or clip belongs to the photo it was taken
 * with, as on the server. Of a file that is there twice one is shown. One that may be the server's waits until its
 * content is read, which takes a moment, rather than be shown twice for that long. With a [condition] only those of
 * them that meet it. SQLite would rather look for the volume, which nearly all files have in common, than by time or
 * [by] what is told.
 */
internal fun phoneTimeline(
    condition: String = "TRUE",
    by: String = "INDEXED BY phone_files_by_time",
): String =
    """
    SELECT f.key, f.taken_at, f.width, f.height, f.is_video * ${Timeline.VIDEO} + ${Timeline.PHONE}
            + (f.clip_offset IS NOT NULL OR f.companion = 0 AND f.is_video = 0 AND EXISTS (
                SELECT 1 FROM phone_files c WHERE c.stem = f.stem AND c.folder = f.folder AND c.volume = f.volume
                    AND c.companion = 1 AND c.is_video = 1)) * ${Timeline.LIVE}
            + (f.is_video = 0 AND (f.companion = 1 OR EXISTS (
                SELECT 1 FROM phone_files c WHERE c.stem = f.stem AND c.folder = f.folder AND c.volume = f.volume
                    AND c.companion = 1 AND c.is_video = 0))) * ${Timeline.RAW},
        ifnull(f.duration_ms, -1), CAST(f.modified || ' ' || f.size AS BLOB), -1, 1
    FROM phone_files f $by
    WHERE $condition AND f.asset_key IS NULL AND f.at_server < ${AtServer.ASKING} AND $MOUNTED
        AND NOT (f.hashed_at IS NULL AND $SAME_SIZE)
        AND NOT (f.companion = 1 AND EXISTS (
            SELECT 1 FROM phone_files p WHERE p.stem = f.stem AND p.folder = f.folder AND p.volume = f.volume
                AND p.companion = 0 AND p.is_video = 0))
        AND (f.sha256 IS NULL OR NOT EXISTS (
            SELECT 1 FROM phone_files c WHERE c.sha256 = f.sha256 AND c.key > f.key
                AND c.volume IN (SELECT name FROM phone_volumes WHERE mounted = 1)))
    ORDER BY f.taken_at DESC, f.key DESC
    """

/** Has [phoneTimeline] look for a file by its key, for which SQLite needs no index. */
internal const val BY_KEY = "NOT INDEXED"

/**
 * The entry that stands for the file of the entry [key], which is gone from the timeline: the asset that had it already,
 * or another copy. Null if there is none.
 */
internal fun phoneSuccessor(
    connection: SQLiteConnection,
    key: Long,
): Long? =
    connection
        .query(
            """
            SELECT ifnull(f.asset_key, (SELECT max(c.key) FROM phone_files c WHERE c.sha256 = f.sha256))
            FROM phone_files f WHERE f.key = ?
            """,
            key,
        ) { it.longOrNull(0) }
        .firstOrNull()
        ?.takeIf { it != key }

/** Files whose content has to be read to tell whether they are something the server or the phone has already. */
internal const val UNREAD_TWINS =
    """
    FROM phone_files f
    WHERE f.hashed_at IS NULL AND $MOUNTED
        AND ($SAME_SIZE OR EXISTS (SELECT 1 FROM phone_files c WHERE c.size = f.size AND c.key != f.key))
    """

/** Files whose own date and clip have not been read. */
internal const val UNREAD_TIMES = "FROM phone_files f WHERE f.time_read = 0 AND $MOUNTED"
