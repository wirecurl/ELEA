package elea.backup

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteDriver
import androidx.sqlite.SQLiteStatement
import androidx.sqlite.execSQL
import elea.media.FileHash
import elea.media.Hashed
import elea.media.MediaItem
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.NO_GENERATION
import elea.media.Volume
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.serialization.json.Json
import java.util.UUID

/** A file in the record of the backup. */
internal data class FileRow(
    val rowId: Long,
    val key: MediaKey,
    val localId: String,
    val kind: MediaKind,
    val folder: String,
    val name: String,
    val createdMillis: Long,
    val generation: Long,
    /** The hash and size of the bytes last read, null when they are unknown or out of date. */
    val sha256: String?,
    val bytes: Long,
    val attempts: Int,
    /** The server's file lacks the position, since the app could not read it then. */
    val stripped: Boolean,
    val uploadId: String?,
) {
    /** Whether it is the copy of what another app handed over, not an item of the media store. */
    val isShared: Boolean get() = key.volume == SHARED_VOLUME
}

/** Where the record keeps shared files. No volume of the media store is called so. */
internal const val SHARED_VOLUME = "shared"

public enum class FileState { PENDING, BACKED_UP, FAILED }

/** What the backup knows about one item of the media store. */
public data class BackedFile(
    val key: MediaKey,
    /** The id the server knows this item by for this device, `Elea-Local-Id`. */
    val localId: String,
    val state: FileState,
    /** The SHA-256 of the original the server has, null before it is backed up. */
    val sha256: String?,
    /** The asset on the server when this phone uploaded the file, null when the server had it already. */
    val assetId: String?,
)

/** The reason of a file that is left out because the user deleted it for good on the server. */
internal const val DELETED = "deleted"

public data class FailedFile(
    val key: MediaKey,
    val kind: MediaKind,
    val name: String,
    /** The server's stable code for the refusal, such as `unsupported_media`, or `deleted` for good on the server. */
    val reason: String,
) {
    /** Whether another app handed it over; the app has the only copy it can send again. */
    val isShared: Boolean get() = key.volume == SHARED_VOLUME
}

internal data class Count(
    val photos: Int,
    val videos: Int,
) {
    val all: Int get() = photos + videos

    fun of(kind: MediaKind): Int =
        when (kind) {
            MediaKind.PHOTO -> photos
            MediaKind.VIDEO -> videos
        }
}

/** How the last run ended, kept so that the next process can tell the user. */
internal data class LastRun(
    val endedMillis: Long?,
    /** When the server last had everything or took a file. */
    val succeededMillis: Long?,
    /** Runs in a row that ended because of the server. */
    val failures: Int = 0,
    /** When to ask the server again unless something new comes up first. */
    val retryMillis: Long = 0,
    /** Until when the server wants no requests at all. */
    val quietMillis: Long = 0,
)

/** What of the queue is meant. */
internal enum class Lane {
    ALL,

    /** Only what other apps handed over, which needs neither the backup nor access to the phone's photos. */
    SHARED,
}

/**
 * What of the phone is backed up, kept in SQLite. Every call blocks and is safe from any thread.
 *
 * Each file gets a random local id when it is first seen and keeps it as long as its row lives: through edits,
 * renames and moves, which leave the media store's id alone, and through a reset of the media store, after which
 * [replace] finds the files again by folder, name, size and time. An id built from the media store's own would name
 * another photo after such a reset, and the server would take that one for backed up.
 */
internal class Record(
    driver: SQLiteDriver,
    path: String,
    private val now: () -> Long,
) : AutoCloseable {
    private val connection: SQLiteConnection = driver.open(path)
    private val changes = MutableStateFlow(0L)

    /** Counts up with every change. */
    val revision: StateFlow<Long> = changes.asStateFlow()

    init {
        // What a user leaves behind when signing out must not linger in free pages.
        read { query("PRAGMA secure_delete = ON") {} }
        write {
            val version = query("PRAGMA user_version") { it.getLong(0) }.single().toInt()
            if (version < VERSIONS.size) {
                VERSIONS.drop(version).flatten().forEach(::execSQL)
                execSQL("PRAGMA user_version = ${VERSIONS.size}")
            }
        }
    }

    override fun close(): Unit = synchronized(this) { connection.close() }

    var settings: BackupSettings
        get() = read { value("settings")?.let { JSON.decodeFromString(it) } ?: BackupSettings() }
        set(value) = write { put("settings", JSON.encodeToString(value)) }

    /** The user all of this is about, null before the first sign-in. */
    val user: String? get() = read { value("user") }

    /** The sign-in the uploads were made with. */
    val device: String? get() = read { value("device") }

    var lastRun: LastRun
        get() =
            read {
                LastRun(
                    value("ended")?.toLong(),
                    value("succeeded")?.toLong(),
                    value("failures")?.toInt() ?: 0,
                    value("retry")?.toLong() ?: 0,
                    value("quiet")?.toLong() ?: 0,
                )
            }
        set(value) =
            write {
                put("ended", value.endedMillis?.toString())
                put("succeeded", value.succeededMillis?.toString())
                put("failures", value.failures.toString())
                put("retry", value.retryMillis.toString())
                put("quiet", value.quietMillis.toString())
            }

    /** What the user was last told to put right. */
    var toldOf: Waiting?
        get() = read { value("told_of")?.let { name -> Waiting.entries.find { it.name == name } } }
        set(value) = write(silent = true) { put("told_of", value?.name) }

    /**
     * Makes this the record of [user], signed in as [device]. The server knows nothing of what an earlier sign-in
     * uploaded under its local ids, so that starts over; hashes stay valid.
     */
    fun belongTo(
        user: String,
        device: String,
    ) = write {
        execSQL(
            "UPDATE files SET uploaded = NULL, asset_id = NULL, upload_id = NULL, stripped = 0, failure = NULL, " +
                "attempts = 0, not_before = 0",
        )
        put("user", user)
        put("device", device)
    }

    /** Forgets everything, the settings too. */
    fun clear() =
        write {
            for (table in listOf("shares", "files", "volumes", "meta")) execSQL("DELETE FROM $table")
        }

    class KnownVolume(
        val version: String,
        val generation: Long?,
        val scope: String,
    )

    fun volume(name: String): KnownVolume? =
        read {
            query("SELECT version, generation, scope FROM volumes WHERE name = ?", name) {
                KnownVolume(it.getText(0), it.longOrNull(1), it.getText(2))
            }.firstOrNull()
        }

    /** Leaves out the files of volumes that are not mounted, such as a memory card's. */
    fun mounted(names: Set<String>) =
        write(silent = true) {
            query("SELECT name, mounted FROM volumes WHERE name <> '$SHARED_VOLUME'") {
                it.getText(0) to (it.getLong(1) == 1L)
            }.filter { (name, mounted) -> mounted != name in names }
                .forEach { (name, mounted) ->
                    run("UPDATE volumes SET mounted = ? WHERE name = ?", if (mounted) 0L else 1L, name)
                    changed()
                }
        }

    /**
     * Takes in what changed on [volume] since the last call: [items] are new or changed, [ids] are all that are there.
     * [scope] is what was looked at, by folders and access.
     */
    fun update(
        volume: Volume,
        scope: String,
        items: List<MediaItem>,
        ids: Set<Long>,
    ) = write {
        items.forEach(::take)
        query("SELECT media_id, present FROM files WHERE volume = ?", volume.name) {
            it.getLong(0) to (it.getLong(1) == 1L)
        }.filter { (id, present) -> present != id in ids }
            .forEach { (id, present) ->
                run(
                    "UPDATE files SET present = ? WHERE volume = ? AND media_id = ?",
                    if (present) 0L else 1L,
                    volume.name,
                    id,
                )
            }
        remember(volume, scope)
    }

    /** Like [update] with all [items] of a volume whose ids may have been given anew. */
    fun replace(
        volume: Volume,
        scope: String,
        items: List<MediaItem>,
    ) = write {
        // Negative ids are free for as long as it takes to find the files again.
        run("UPDATE files SET media_id = -rowid, present = 0 WHERE volume = ?", volume.name)
        for (item in items) {
            run(
                "UPDATE files SET media_id = ?, present = 1, generation = ? WHERE rowid = (SELECT rowid FROM files " +
                    "WHERE volume = ? AND media_id < 0 AND folder = ? AND name = ? AND size = ? AND modified = ? " +
                    "LIMIT 1)",
                item.key.id,
                item.generation,
                volume.name,
                item.folder,
                item.name,
                item.size,
                item.modifiedSeconds,
            )
            take(item)
        }
        run("DELETE FROM files WHERE volume = ? AND media_id < 0", volume.name)
        remember(volume, scope)
    }

    private fun SQLiteConnection.remember(
        volume: Volume,
        scope: String,
    ) = run(
        "INSERT OR REPLACE INTO volumes (name, version, generation, scope, mounted) VALUES (?, ?, ?, ?, 1)",
        volume.name,
        volume.version,
        volume.generation,
        scope,
    )

    private fun take(item: MediaItem) {
        val known =
            connection
                .query(
                    "SELECT size, modified, hashed_at, generation FROM files WHERE volume = ? AND media_id = ?",
                    item.key.volume,
                    item.key.id,
                ) { Seen(it.getLong(0), it.getLong(1), it.longOrNull(2), it.getLong(3)) }
                .firstOrNull()
        if (known == null) {
            connection.run(
                "INSERT INTO files (volume, media_id, local_id, kind, folder, name, size, modified, created, " +
                    "arrived, generation, present) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, 1)",
                item.key.volume,
                item.key.id,
                UUID.randomUUID().toString(),
                item.kind.name,
                item.folder,
                item.name,
                item.size,
                item.modifiedSeconds,
                item.createdMillis,
                item.addedSeconds,
                item.generation,
            )
            return
        }
        connection.run(
            "UPDATE files SET kind = ?, folder = ?, name = ?, size = ?, modified = ?, created = ?, generation = ?, " +
                "present = 1 WHERE volume = ? AND media_id = ?",
            item.kind.name,
            item.folder,
            item.name,
            item.size,
            item.modifiedSeconds,
            item.createdMillis,
            item.generation,
            item.key.volume,
            item.key.id,
        )
        // Times count in seconds, so a change right after the file was read may leave size and time as they were.
        val racy =
            known.hashedAtMillis != null &&
                (item.generation != known.generation || item.generation == NO_GENERATION) &&
                item.modifiedSeconds * MILLIS >= known.hashedAtMillis - RACY_MILLIS
        if (racy || item.size != known.size || item.modifiedSeconds != known.modifiedSeconds) {
            connection.run(
                "UPDATE files SET $UNREAD, failure = NULL, attempts = 0, not_before = 0, arrived = ? " +
                    "WHERE volume = ? AND media_id = ?",
                now() / MILLIS,
                item.key.volume,
                item.key.id,
            )
        }
    }

    private class Seen(
        val size: Long,
        val modifiedSeconds: Long,
        val hashedAtMillis: Long?,
        val generation: Long,
    )

    /** Files that went up without their position are to go up again, now that it can be read. */
    fun redoStripped() =
        write(silent = true) {
            run("UPDATE files SET $UNREAD WHERE stripped = 1 AND sha256 = uploaded")
            if (query("SELECT changes()") { it.getLong(0) }.single() > 0) changed()
        }

    /**
     * The next files of [kinds] to upload, at most [limit]. The latest arrivals come first, which puts a new photo
     * before all that was on the phone when the backup was turned on.
     */
    fun next(
        kinds: Set<MediaKind>,
        limit: Int,
        lane: Lane = Lane.ALL,
    ): List<FileRow> =
        read {
            query(
                "SELECT $COLUMNS FROM files WHERE ${lane.pending} AND not_before <= ? AND kind IN (${kinds.list()}) " +
                    "ORDER BY arrived DESC, created DESC, rowid DESC LIMIT ?",
                now(),
                limit.toLong(),
                read = ::fileRow,
            )
        }

    /** The time at which the first file of [kinds] that is resting after a failure may be tried again. */
    fun nextDueMillis(
        kinds: Set<MediaKind>,
        lane: Lane = Lane.ALL,
    ): Long? =
        read {
            query("SELECT min(not_before) FROM files WHERE ${lane.pending} AND kind IN (${kinds.list()})") {
                it.longOrNull(0)
            }.single()
        }

    fun left(lane: Lane = Lane.ALL): Count = read { count(lane.pending) }

    fun backedUp(): Count = read { count("sha256 IS NOT NULL AND sha256 = uploaded AND $PRESENT") }

    /** Which of [hashes] the server was brought, by whatever file. */
    fun atServer(hashes: List<String>): Set<String> {
        val wanted = hashes.toSet()
        // One look at all of them, as nothing is found by its hash here.
        return read { query("SELECT DISTINCT uploaded FROM files WHERE uploaded IS NOT NULL") { it.getText(0) } }
            .filterTo(HashSet()) { it in wanted }
    }

    fun leftBytes(lane: Lane = Lane.ALL): Long =
        read { query("SELECT coalesce(sum(size), 0) FROM files WHERE ${lane.pending}") { it.getLong(0) }.single() }

    fun failedCount(): Int = read { count("failure IS NOT NULL AND $PRESENT").all }

    fun deletedCount(): Int = read { count("failure = '$DELETED' AND $PRESENT").all }

    fun failed(): List<FailedFile> =
        read {
            query(
                "SELECT volume, media_id, kind, name, failure FROM files WHERE failure IS NOT NULL AND $PRESENT " +
                    "ORDER BY arrived DESC, rowid DESC",
            ) {
                FailedFile(
                    MediaKey(it.getText(0), it.getLong(1)),
                    MediaKind.valueOf(it.getText(2)),
                    it.getText(3),
                    it.getText(4),
                )
            }
        }

    /** The files on [volume], or only the one with this media store [id]. */
    fun files(
        volume: String,
        id: Long? = null,
    ): List<BackedFile> =
        read {
            query(
                "SELECT media_id, local_id, sha256, uploaded, asset_id, failure FROM files " +
                    "WHERE volume = ?1 AND media_id > 0 AND (?2 IS NULL OR media_id = ?2)",
                volume,
                id,
            ) {
                val uploaded = it.textOrNull(3)
                BackedFile(
                    MediaKey(volume, it.getLong(0)),
                    it.getText(1),
                    when {
                        it.textOrNull(5) != null -> FileState.FAILED
                        uploaded != null && uploaded == it.textOrNull(2) -> FileState.BACKED_UP
                        else -> FileState.PENDING
                    },
                    uploaded,
                    it.textOrNull(4),
                )
            }
        }

    /**
     * What was read of files at [sinceMillis] or later, or ever if that is 0. Of a file the server has without its
     * position, that version's hash, since it is the same picture.
     */
    fun hashes(sinceMillis: Long): List<FileHash> =
        read {
            query(
                "SELECT volume, media_id, size, modified, " +
                    "CASE stripped WHEN 1 THEN uploaded ELSE sha256 END AS hash, ifnull(hashed_at, 0) AS at " +
                    "FROM files WHERE media_id > 0 AND volume <> '$SHARED_VOLUME' AND hash IS NOT NULL AND at >= ?",
                sinceMillis,
            ) {
                FileHash(
                    MediaKey(it.getText(0), it.getLong(1)),
                    it.getLong(2),
                    it.getLong(3),
                    it.getText(4),
                    it.getLong(5),
                )
            }
        }

    /** Keeps what was read, unless the media store has reported a change to the file since [row]. */
    fun hashed(
        row: FileRow,
        hashed: Hashed,
        startedMillis: Long,
        locations: Boolean,
    ) = write {
        run(
            "UPDATE files SET sha256 = ?1, bytes = ?2, hashed_at = ?3, " +
                "stripped = CASE WHEN ?4 AND uploaded = ?1 THEN 0 ELSE stripped END " +
                "WHERE rowid = ?5 AND generation = ?6",
            hashed.sha256,
            hashed.size,
            startedMillis,
            if (locations) 1L else 0L,
            row.rowId,
            row.generation,
        )
    }

    fun begun(
        row: FileRow,
        uploadId: String?,
    ) = write(silent = true) { run("UPDATE files SET upload_id = ? WHERE rowid = ?", uploadId, row.rowId) }

    /**
     * The server has the bytes of [row]. A file that changed since then stays pending: what counts is whether the
     * uploaded hash is still the file's.
     */
    fun uploaded(
        row: FileRow,
        assetId: String?,
        stripped: Boolean,
    ) = write {
        run(
            "UPDATE files SET uploaded = ?, asset_id = ?, stripped = ?, upload_id = NULL, " +
                "failure = NULL, attempts = 0, not_before = 0 WHERE rowid = ?",
            row.sha256,
            assetId,
            if (stripped) 1L else 0L,
            row.rowId,
        )
        put(wanted(row.localId), null)
    }

    /** The bytes last read are out of date. */
    fun outdated(row: FileRow) = write { run("UPDATE files SET $UNREAD WHERE rowid = ?", row.rowId) }

    fun gone(row: FileRow) = write { run("UPDATE files SET present = 0 WHERE rowid = ?", row.rowId) }

    /** Tries the file again no earlier than [untilMillis]; others go first. */
    fun defer(
        row: FileRow,
        untilMillis: Long,
    ) = write {
        run("UPDATE files SET attempts = attempts + 1, not_before = ? WHERE rowid = ?", untilMillis, row.rowId)
    }

    /** The server refused the file for good; it is not sent again unless it changes or the user asks for it. */
    fun failed(
        row: FileRow,
        reason: String,
    ) = write {
        run("UPDATE files SET failure = ?, upload_id = NULL WHERE rowid = ?", reason, row.rowId)
    }

    /** Whether the user asked for the file after it was left out as deleted for good on the server. */
    fun isWanted(row: FileRow): Boolean = read { value(wanted(row.localId)) != null }

    /** Lifts the refusal and rest of the item [key], or of all. */
    fun retry(key: MediaKey?) =
        write {
            query(
                "SELECT local_id FROM files WHERE failure = '$DELETED' " +
                    "AND (?1 IS NULL OR volume = ?1 AND media_id = ?2)",
                key?.volume,
                key?.id,
            ) { it.getText(0) }.forEach { put(wanted(it), "") }
            if (key == null) {
                run("UPDATE files SET $RETRY")
            } else {
                run("UPDATE files SET $RETRY WHERE volume = ? AND media_id = ?", key.volume, key.id)
            }
        }

    /** The server forgot at [forgottenAt] what the user deleted for good, so what was left out for it is due again. */
    fun redoDeleted(forgottenAt: String?) {
        if (forgottenAt == read { value("forgotten") }) return
        write {
            run("UPDATE files SET $RETRY WHERE failure = '$DELETED'")
            put("forgotten", forgottenAt)
        }
    }

    /** Lifts every rest, but not what was refused. */
    fun wake() =
        write {
            run("UPDATE files SET not_before = 0 WHERE not_before > 0")
            put("retry", null)
        }

    /** Queues the copies of shared [files] for [target]. */
    fun share(
        files: List<SharedFile>,
        target: ShareTarget,
    ) = write {
        run(
            "INSERT OR IGNORE INTO volumes (name, version, scope, mounted) VALUES (?, '', '', 1)",
            SHARED_VOLUME,
        )
        for (file in files) {
            run(
                "INSERT INTO files (volume, media_id, local_id, kind, folder, name, size, modified, created, " +
                    "arrived, generation, present, sha256, bytes, hashed_at) " +
                    "SELECT ?1, ifnull(max(media_id), 0) + 1, ?2, ?3, " +
                    "'', ?4, ?5, ?6 / $MILLIS, ?6, ?6 / $MILLIS, $NO_GENERATION, 1, ?7, ?5, ?6 " +
                    "FROM files WHERE volume = ?1",
                SHARED_VOLUME,
                file.id,
                file.kind.name,
                file.name,
                file.size,
                now(),
                file.sha256,
            )
            run("INSERT INTO shares (file, target) VALUES (last_insert_rowid(), ?)", JSON.encodeToString(target))
        }
    }

    /** What is still to be done about a shared file. */
    class Share(
        val target: ShareTarget,
        /** The asset once the file is on the server. */
        val assetId: String?,
    )

    fun share(row: FileRow): Share? =
        read {
            query("SELECT target, asset_id FROM shares JOIN files ON files.rowid = file WHERE file = ?", row.rowId) {
                Share(JSON.decodeFromString(it.getText(0)), it.textOrNull(1))
            }.firstOrNull()
        }

    /** The local ids of all shared files. */
    fun sharedIds(): Set<String> =
        read { query("SELECT local_id FROM files WHERE volume = '$SHARED_VOLUME'") { it.getText(0) }.toSet() }

    /** The shared file is on the server, though perhaps not yet where it is to go. */
    fun arrived(
        row: FileRow,
        assetId: String,
    ) = write(silent = true) {
        run("UPDATE files SET asset_id = ?, upload_id = NULL WHERE rowid = ?", assetId, row.rowId)
    }

    /** Forgets the shared file with this [localId], for it is where it was to go or the user gave it up. */
    fun forget(localId: String) =
        write {
            run("DELETE FROM shares WHERE file IN (SELECT rowid FROM files WHERE local_id = ?)", localId)
            run("DELETE FROM files WHERE local_id = ? AND volume = '$SHARED_VOLUME'", localId)
        }

    private fun fileRow(row: SQLiteStatement) =
        FileRow(
            rowId = row.getLong(0),
            key = MediaKey(row.getText(1), row.getLong(2)),
            localId = row.getText(3),
            kind = MediaKind.valueOf(row.getText(4)),
            folder = row.getText(5),
            name = row.getText(6),
            createdMillis = row.getLong(7),
            generation = row.getLong(8),
            sha256 = row.textOrNull(9),
            bytes = row.longOrNull(10) ?: 0,
            attempts = row.getLong(11).toInt(),
            stripped = row.getLong(12) == 1L,
            uploadId = row.textOrNull(13),
        )

    private fun SQLiteConnection.count(where: String): Count {
        val counts =
            query("SELECT kind, count(*) FROM files WHERE $where GROUP BY kind") {
                MediaKind.valueOf(it.getText(0)) to it.getLong(1).toInt()
            }.toMap()
        return Count(counts[MediaKind.PHOTO] ?: 0, counts[MediaKind.VIDEO] ?: 0)
    }

    private fun SQLiteConnection.value(name: String): String? =
        query("SELECT value FROM meta WHERE name = ?", name) { it.getText(0) }.firstOrNull()

    private fun SQLiteConnection.put(
        name: String,
        value: String?,
    ) = if (value == null) {
        run("DELETE FROM meta WHERE name = ?", name)
    } else {
        run("INSERT OR REPLACE INTO meta (name, value) VALUES (?, ?)", name, value)
    }

    private fun wanted(localId: String) = "wanted/$localId"

    private fun <T> read(block: SQLiteConnection.() -> T): T = synchronized(this) { connection.block() }

    /** Runs [block] in a transaction. A [silent] one says itself when it [changed] something worth a look. */
    private fun write(
        silent: Boolean = false,
        block: SQLiteConnection.() -> Unit,
    ) {
        synchronized(this) {
            connection.execSQL("BEGIN IMMEDIATE")
            var done = false
            try {
                connection.block()
                connection.execSQL("COMMIT")
                done = true
            } finally {
                if (!done) connection.execSQL("ROLLBACK")
            }
        }
        if (!silent) changed()
    }

    private fun changed() = changes.update { it + 1 }

    private val Lane.pending: String
        get() =
            when (this) {
                Lane.ALL -> PENDING
                Lane.SHARED -> "$PENDING AND volume = '$SHARED_VOLUME'"
            }

    private companion object {
        val JSON = Json { ignoreUnknownKeys = true }
        const val MILLIS = 1000
        const val RACY_MILLIS = 2000
        const val COLUMNS =
            "rowid, volume, media_id, local_id, kind, folder, name, created, generation, sha256, bytes, attempts, " +
                "stripped, upload_id"
        const val PRESENT = "present = 1 AND volume IN (SELECT name FROM volumes WHERE mounted = 1)"
        const val PENDING = "$PRESENT AND failure IS NULL AND (sha256 IS NULL OR uploaded IS NOT sha256)"
        const val UNREAD = "sha256 = NULL, hashed_at = NULL, upload_id = NULL"
        const val RETRY = "failure = NULL, attempts = 0, not_before = 0"

        val VERSION_1 =
            listOf(
                "CREATE TABLE meta (name TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID",
                "CREATE TABLE volumes (name TEXT PRIMARY KEY, version TEXT NOT NULL, generation INTEGER, " +
                    "scope TEXT NOT NULL, mounted INTEGER NOT NULL) WITHOUT ROWID",
                "CREATE TABLE files (rowid INTEGER PRIMARY KEY, volume TEXT NOT NULL, media_id INTEGER NOT NULL, " +
                    "local_id TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, folder TEXT NOT NULL, name TEXT NOT NULL, " +
                    "size INTEGER NOT NULL, modified INTEGER NOT NULL, created INTEGER NOT NULL, " +
                    "arrived INTEGER NOT NULL, generation INTEGER NOT NULL, present INTEGER NOT NULL, " +
                    "sha256 TEXT, bytes INTEGER, hashed_at INTEGER, uploaded TEXT, asset_id TEXT, " +
                    "stripped INTEGER NOT NULL DEFAULT 0, upload_id TEXT, failure TEXT, " +
                    "attempts INTEGER NOT NULL DEFAULT 0, not_before INTEGER NOT NULL DEFAULT 0, " +
                    "UNIQUE (volume, media_id))",
                "CREATE INDEX files_by_arrival ON files (arrived DESC, created DESC)",
            )
        val VERSION_2 = listOf("CREATE TABLE shares (file INTEGER PRIMARY KEY, target TEXT NOT NULL)")

        /** What each version of the record adds. One that was released never changes. */
        val VERSIONS = listOf(VERSION_1, VERSION_2)

        fun Set<MediaKind>.list() = joinToString { "'${it.name}'" }
    }
}

private fun <T> SQLiteConnection.query(
    sql: String,
    vararg values: Any?,
    read: (SQLiteStatement) -> T,
): List<T> =
    prepare(sql).use { statement ->
        statement.bind(values)
        buildList { while (statement.step()) add(read(statement)) }
    }

private fun SQLiteConnection.run(
    sql: String,
    vararg values: Any?,
) {
    prepare(sql).use {
        it.bind(values)
        it.step()
    }
}

private fun SQLiteStatement.bind(values: Array<out Any?>) =
    values.forEachIndexed { index, value ->
        when (value) {
            null -> bindNull(index + 1)
            is Long -> bindLong(index + 1, value)
            is String -> bindText(index + 1, value)
            else -> error("no column holds a ${value::class}")
        }
    }

private fun SQLiteStatement.textOrNull(index: Int) = if (isNull(index)) null else getText(index)

private fun SQLiteStatement.longOrNull(index: Int) = if (isNull(index)) null else getLong(index)
