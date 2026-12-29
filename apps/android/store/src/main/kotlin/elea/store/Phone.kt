package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteException
import androidx.sqlite.SQLiteStatement
import elea.media.Clip
import elea.media.FileHash
import elea.media.Hashed
import elea.media.MediaFacts
import elea.media.MediaIndex
import elea.media.MediaItem
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.NO_GENERATION
import elea.media.Volume
import elea.media.guessed
import elea.media.hashed
import elea.media.withoutTags
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.delay
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.flowOn
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
import kotlinx.coroutines.withContext
import java.io.IOException
import java.time.ZoneId
import java.util.concurrent.ConcurrentHashMap
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource

/** A file on the phone. */
public data class PhoneFile(
    val media: MediaKey,
    val kind: MediaKind,
    val mimeType: String?,
    /** The path of its folder on its volume, such as `DCIM/Camera/`. */
    val folder: String,
    val name: String,
    val size: Long,
    val modifiedSeconds: Long,
    /** The wall clock where it was taken, in milliseconds as if it were UTC. */
    val takenAt: Long,
    val width: Int?,
    val height: Int?,
    val durationMs: Long?,
    /** The video inside a motion photo. */
    val clip: Clip? = null,
)

/**
 * The photos and videos on the phone, as entries of the timeline for as long as the server does not have them. The
 * media store says which there are; [update] takes that in and only ever reads.
 */
public class Phone internal constructor(
    private val database: Database,
    private val revision: Flow<Long>,
    private val changed: () -> Unit,
    private val now: () -> Long = System::currentTimeMillis,
    private val zone: () -> ZoneId = ZoneId::systemDefault,
) {
    private val updating = Mutex()
    private val hashing = Mutex()

    /** What the backup read of files that are not taken in yet. */
    private val early = ConcurrentHashMap<MediaKey, FileHash>()

    /** Up to when it is known what the backup has read. */
    private var heardMillis = 0L

    /**
     * Keeps the entries in line with what [index] has in the [folders], for as long as it runs. [looks] emits once it
     * listens to the media store and whenever that may have changed. [read] says what the backup has read of files
     * since a time, which spares reading them again, and [reads] emits when there may be more of that.
     */
    public suspend fun follow(
        index: MediaIndex,
        folders: Flow<Set<String>>,
        looks: Flow<Any?>,
        reads: Flow<Any?>,
        read: suspend (sinceMillis: Long) -> List<FileHash>,
    ) {
        suspend fun hear() {
            val hashes = read(heardMillis)
            learn(hashes)
            heardMillis = maxOf(heardMillis, hashes.maxOfOrNull { it.readAtMillis } ?: 0)
        }
        // First, so that nothing is read that the backup has read already.
        hear()
        coroutineScope {
            launch {
                reads.conflate().collect {
                    hear()
                    delay(HEARING)
                }
            }
            launch { revision.conflate().collect { settle(index) } }
            combine(folders.distinctUntilChanged(), looks) { chosen, _ -> chosen }
                .collectLatest { update(index, it) }
        }
    }

    /**
     * Brings the entries in line with what [index] has in [folders]: first which there are, then, which may take
     * minutes the first time, what only the files themselves can say. Stops there when it is cancelled and goes on the
     * next time.
     */
    internal suspend fun update(
        index: MediaIndex,
        folders: Set<String>,
    ) {
        updating.withLock {
            withContext(Dispatchers.IO) {
                try {
                    val access = index.access()
                    val seen = if (access.any) index.volumes() else emptyList()
                    val scope = "$access ${folders.sorted().joinToString("|")}"
                    if (mount(seen.map { it.name }.toSet(), hidden = !access.any)) changed()
                    for (volume in seen) {
                        if (take(index, volume, folders, scope, incremental = access.all)) changed()
                    }
                    learn(early.values.toList())
                    settle(index)
                    read(UNREAD_TIMES) { facts(index, it, access.locations) }
                } catch (_: SQLiteException) {
                    // The phone is full, which the sync tells; the next look tries again.
                }
            }
        }
    }

    /** Reads the files that may be something the server or the phone has already, which decides whether they show. */
    private suspend fun settle(index: MediaIndex) =
        hashing.withLock {
            withContext(Dispatchers.IO) {
                try {
                    val locations = index.access().locations
                    read(UNREAD_TWINS) { hash(index, it, locations) }
                } catch (_: SQLiteException) {
                    // As in [update].
                }
            }
        }

    /** Takes over what the backup has read already, as the server has it or will get it. */
    internal suspend fun learn(hashes: List<FileHash>) =
        withContext(Dispatchers.IO) {
            try {
                val news = hashes.chunked(LOOK).sumOf { part -> database.write { learn(it, part) } }
                if (news > 0) changed()
            } catch (_: SQLiteException) {
                // As in [update].
            }
        }

    private fun learn(
        connection: SQLiteConnection,
        hashes: List<FileHash>,
    ): Int =
        connection
            .prepare(
                "SELECT key, sha256 FROM phone_files WHERE volume = ? AND media_id = ? AND size = ? AND modified = ?",
            ).use { find ->
                hashes.count { hash ->
                    find.reset()
                    find.bind(hash.key.volume, hash.key.id, hash.size, hash.modifiedSeconds)
                    if (!find.step()) {
                        early[hash.key] = hash
                        return@count false
                    }
                    early.remove(hash.key)
                    val key = find.getLong(0)
                    val content = hash.sha256.hexToByteArray()
                    val isNew = find.isNull(1) || !find.getBlob(1).contentEquals(content)
                    if (isNew) connection.know(key, content, hash.readAtMillis)
                    isNew
                }
            }

    /** The file an entry stands for, and again whenever that changes; null once the server has it or it is gone. */
    public fun file(key: Long): Flow<PhoneFile?> =
        revision
            .map { database.look { it.files("f.key = ? AND f.asset_key IS NULL", key).firstOrNull() } }
            .distinctUntilChanged()
            .flowOn(Dispatchers.IO)

    /**
     * The phone's own file with the picture that the entry [key] shows, be it only on the phone or on the server too;
     * null when the phone has none, or not in that version, which includes an edit that only the phone has drawn yet.
     * Of a trimmed video that is its own file until the server has a picture of the part.
     */
    public suspend fun picture(key: Long): PhoneFile? =
        shownFile(key) { !it.isRedrawn && it.trim?.state != EditState.READY }

    /** As [picture], but only a file that holds just what the entry shows, and nothing a trim took away. */
    public suspend fun toHandOut(key: Long): PhoneFile? = shownFile(key) { !it.isRedrawn && it.trim == null }

    private suspend fun shownFile(
        key: Long,
        shows: (Asset) -> Boolean,
    ): PhoneFile? =
        withContext(Dispatchers.IO) {
            database.look { connection ->
                val asset = readAsset(connection, key)
                when {
                    asset == null -> connection.files("f.key = ? AND f.asset_key IS NULL", key).firstOrNull()
                    shows(asset) -> connection.files(WITH_RESOURCE, key, asset.shown.id).firstOrNull()
                    else -> null
                }
            }
        }

    /** The phone's own file the asset with this [key] is made from, without its edit; null when the phone has none. */
    public suspend fun unedited(key: Long): PhoneFile? =
        withContext(Dispatchers.IO) {
            database.look { connection ->
                readAsset(connection, key)?.let { connection.files(WITH_RESOURCE, key, it.file.id).firstOrNull() }
            }
        }

    /** The phone's own file with the photo with this [key] as it was taken; null when it shows as that, or without one. */
    public suspend fun original(key: Long): PhoneFile? =
        withContext(Dispatchers.IO) {
            database.look { connection ->
                readAsset(connection, key)?.original?.let {
                    connection.files(WITH_RESOURCE, key, it.id).firstOrNull()
                }
            }
        }

    /**
     * The phone's own file with what the entry [key] plays, be it only on the phone or on the server too: its video, or
     * for a photo with motion the [clip][PhoneFile.clip] in it or the file next to it. Null when the phone has none.
     */
    public suspend fun video(key: Long): PhoneFile? =
        withContext(Dispatchers.IO) {
            database.look { connection ->
                val asset = readAsset(connection, key)
                val file =
                    if (asset == null) {
                        connection.files("f.key = ? AND f.asset_key IS NULL", key).firstOrNull()?.let {
                            if (it.plays) it else connection.files(CLIP_NEXT_TO, key).firstOrNull()
                        }
                    } else {
                        connection.files(WITH_RESOURCE, key, (asset.pairedVideo ?: asset.shown).id).firstOrNull()
                    }
                file?.takeIf { it.plays }
            }
        }

    private val PhoneFile.plays get() = kind == MediaKind.VIDEO || clip != null

    /**
     * The entry that stands for the file of the entry [key], which is gone from the timeline: the asset that had it
     * already, or another copy. Null if there is none.
     */
    public suspend fun successor(key: Long): Long? =
        withContext(Dispatchers.IO) {
            database.look { connection ->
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
            }
        }

    /**
     * All the files of the entries with these keys that are only on the phone: a photo with its RAW and clip, and every
     * copy of each.
     */
    public suspend fun filesOf(keys: LongArray): List<PhoneFile> =
        withContext(Dispatchers.IO) {
            database.look { connection -> keys.flatMap { connection.files(WITH_ENTRY, it) }.distinctBy { it.media } }
        }

    /** Says whether that changed anything. [hidden] files are gone for the app, those of a volume may come back. */
    private fun mount(
        names: Set<String>,
        hidden: Boolean,
    ): Boolean =
        database.write { connection ->
            if (hidden) {
                val had = connection.query("SELECT 1 FROM phone_volumes LIMIT 1") {}.isNotEmpty()
                if (had) listOf("phone_files", "phone_volumes").forEach { connection.run("DELETE FROM $it") }
                return@write had
            }
            val before = connection.query("SELECT name FROM phone_volumes WHERE mounted = 1") { it.getText(0) }.toSet()
            val known = connection.query("SELECT name FROM phone_volumes") { it.getText(0) }
            known.forEach { connection.run("UPDATE phone_volumes SET mounted = ? WHERE name = ?", it in names, it) }
            before != names.intersect(known.toSet())
        }

    private class Known(
        val version: String,
        val generation: Long?,
        val scope: String,
    )

    /** What the store knows of a file. */
    private class Seen(
        val key: Long,
        val size: Long,
        val modified: Long,
        val generation: Long,
        val hashedAt: Long?,
        val folder: String,
        val name: String,
    )

    /** Takes in what changed on [volume]; says whether anything did. */
    private suspend fun take(
        index: MediaIndex,
        volume: Volume,
        folders: Set<String>,
        scope: String,
        incremental: Boolean,
    ): Boolean {
        val known =
            database.look { connection ->
                connection
                    .query("SELECT version, generation, scope FROM phone_volumes WHERE name = ?", volume.name) {
                        Known(it.getText(0), it.longOrNull(1), it.getText(2))
                    }.firstOrNull()
            }
        val generation = volume.generation
        val since = known?.generation?.takeIf { incremental && known.scope == scope && known.version == volume.version }
        if (since != null && since == generation) return false
        val partly = since != null && generation != null && since < generation
        val items = index.items(volume, folders, since.takeIf { partly })
        // Read after the items: one that is in neither comes with the next generation.
        val ids = if (partly) index.ids(volume, folders) else items.mapTo(HashSet()) { it.key.id }
        val moved = known != null && known.version != volume.version
        val seen = database.look { it.seen(volume) }
        val news = items.filter { item -> moved || seen[item.key.id].let { it == null || it.differs(item) } }
        val read = if (!moved && news.size <= AT_ONCE) readAtOnce(index, news, seen) else emptyMap()
        return database.write { connection ->
            val here = if (moved) connection.renumber(volume, items) else seen
            Writer(connection).use { writer ->
                news.forEach { writer.put(it, here[it.key.id], read[it.key]) }
            }
            val gone = here.keys - ids
            gone.forEach {
                connection.run("DELETE FROM phone_files WHERE volume = ? AND media_id = ?", volume.name, it)
            }
            if (known != null && known.scope != scope) {
                // With the permission for positions, videos get another time.
                connection.run("UPDATE phone_files SET time_read = 0 WHERE is_video = 1 AND volume = ?", volume.name)
            }
            findAssets(connection)
            connection.run(
                "INSERT OR REPLACE INTO phone_volumes (name, version, generation, scope, mounted) VALUES (?, ?, ?, ?, 1)",
                volume.name,
                volume.version,
                generation,
                scope,
            )
            known == null || news.isNotEmpty() || gone.isNotEmpty()
        }
    }

    private fun Seen.differs(item: MediaItem) =
        generation != item.generation || size != item.size || modified != item.modifiedSeconds ||
            folder != item.folder || name != item.name

    private fun SQLiteConnection.seen(volume: Volume): Map<Long, Seen> {
        val seen = HashMap<Long, Seen>()
        query(
            "SELECT media_id, key, size, modified, generation, hashed_at, folder, name FROM phone_files WHERE volume = ?",
            volume.name,
        ) {
            seen[it.getLong(0)] =
                Seen(
                    it.getLong(1),
                    it.getLong(2),
                    it.getLong(3),
                    it.getLong(4),
                    it.longOrNull(5),
                    it.getText(6),
                    it.getText(7),
                )
        }
        return seen
    }

    /** After the media store gave its ids anew, finds the files again that are as they were. */
    private fun SQLiteConnection.renumber(
        volume: Volume,
        items: List<MediaItem>,
    ): Map<Long, Seen> {
        // Keys are negative, which no id is.
        run("UPDATE phone_files SET media_id = key WHERE volume = ?", volume.name)
        val byFile =
            seen(volume).values.groupByTo(HashMap()) { listOf(it.folder, it.name, it.size, it.modified) }
        prepare("UPDATE phone_files SET media_id = ? WHERE key = ?").use { update ->
            items.forEach { item ->
                byFile[listOf(item.folder, item.name, item.size, item.modifiedSeconds)]
                    ?.removeLastOrNull()
                    ?.let { update.again(item.key.id, it.key) }
            }
        }
        return seen(volume)
    }

    /** What a file itself says; no [facts] when it cannot be read. */
    private class Read(
        val facts: MediaFacts?,
        val hash: ByteArray?,
        val hashedAt: Long?,
    )

    /** A few new files are read before they are shown, so that a photo just taken never moves or turns up twice. */
    private suspend fun readAtOnce(
        index: MediaIndex,
        news: List<MediaItem>,
        seen: Map<Long, Seen>,
    ): Map<MediaKey, Read> {
        val locations = index.access().locations
        return news
            .filter { item ->
                seen[item.key.id].let { it == null || it.size != item.size || it.modified != item.modifiedSeconds }
            }.parallel { it.key to readAll(index, it, locations) }
            .toMap()
    }

    private suspend fun readAll(
        index: MediaIndex,
        item: MediaItem,
        locations: Boolean,
    ): Read {
        val facts = factsOf(index, item, locations)
        val heard = early[item.key]?.takeIf { it.size == item.size && it.modifiedSeconds == item.modifiedSeconds }
        if (heard != null) return Read(facts, heard.sha256.hexToByteArray(), heard.readAtMillis)
        val sameSize =
            """
            SELECT 1 WHERE EXISTS (SELECT 1 FROM resources WHERE size = ?1)
                OR EXISTS (SELECT 1 FROM phone_files WHERE size = ?1)
            """
        if (database.look { it.query(sameSize, item.size) {} }.isEmpty()) return Read(facts, null, null)
        val started = now()
        return Read(facts, hashOf(index, item.key, item.kind, locations), started)
    }

    /** Reads what [which] names, the newest first, and has it written, a batch at a time. */
    private suspend fun read(
        which: String,
        batch: suspend (List<MediaItem>) -> Boolean,
    ) {
        var told = TimeSource.Monotonic.markNow() - PAUSE
        var untold = false
        while (true) {
            val items =
                database.look { it.query("$PHONE_ITEM $which ORDER BY f.taken_at DESC LIMIT $LOOK", row = ::phoneItem) }
            if (items.isEmpty()) break
            for (part in items.chunked(BATCH)) {
                untold = batch(part) || untold
                // A large timeline takes a while to read again.
                if (untold && told.elapsedNow() > PAUSE) {
                    changed()
                    told = TimeSource.Monotonic.markNow()
                    untold = false
                }
            }
        }
        if (untold) changed()
    }

    private suspend fun facts(
        index: MediaIndex,
        items: List<MediaItem>,
        locations: Boolean,
    ): Boolean {
        val facts = items.parallel { it to factsOf(index, it, locations) }
        return database.write { connection ->
            connection
                .prepare(
                    """
                    UPDATE phone_files SET taken_at = ifnull(?, taken_at), clip_offset = ?, clip_length = ?,
                        time_read = 1
                    WHERE volume = ? AND media_id = ? AND size = ? AND modified = ?
                    """,
                ).use { update ->
                    facts.count { (item, facts) ->
                        val time = facts?.takenAt
                        val clip = facts?.clip
                        update.again(
                            time,
                            clip?.offset,
                            clip?.length,
                            item.key.volume,
                            item.key.id,
                            item.size,
                            item.modifiedSeconds,
                        )
                        // What it was before is what was guessed, and no clip.
                        (time != null && time != guess(item)) || clip != null
                    }
                }
        } > 0
    }

    private fun guess(item: MediaItem) = item.guessed(zone())

    /** What the file says, with the time the server takes when it does not name one; null when it cannot be read. */
    private fun factsOf(
        index: MediaIndex,
        item: MediaItem,
        locations: Boolean,
    ): MediaFacts? =
        try {
            index.facts(item.key, item.kind, locations).let { it.copy(takenAt = it.takenAt ?: item.withoutTags) }
        } catch (_: IOException) {
            null
        }

    private suspend fun hash(
        index: MediaIndex,
        items: List<MediaItem>,
        locations: Boolean,
    ): Boolean {
        val started = now()
        val hashes = items.map { it to hashOf(index, it.key, it.kind, locations) }
        database.write { connection ->
            hashes.forEach { (item, hash) ->
                connection
                    .query(
                        "SELECT key FROM phone_files WHERE volume = ? AND media_id = ? AND size = ? AND modified = ?",
                        item.key.volume,
                        item.key.id,
                        item.size,
                        item.modifiedSeconds,
                    ) { it.getLong(0) }
                    .forEach { connection.know(it, hash, started) }
            }
        }
        return true
    }

    /** Null when the file cannot be read; then only a change makes it worth another try. */
    private suspend fun hashOf(
        index: MediaIndex,
        key: MediaKey,
        kind: MediaKind,
        locations: Boolean,
    ): ByteArray? {
        val context = currentCoroutineContext()
        return try {
            val hashed: Hashed = index.open(key, kind, locations).use { file -> file.hashed { context.ensureActive() } }
            hashed.sha256.hexToByteArray()
        } catch (_: IOException) {
            null
        }
    }

    /** Writes what the media store says of files. */
    private inner class Writer(
        private val connection: SQLiteConnection,
    ) : AutoCloseable {
        private var next = newFileKey(connection)
        private val insert =
            connection.prepare(
                """
                INSERT INTO phone_files (key, volume, media_id, is_video, mime_type, folder, name, stem, companion, size,
                    modified, media_taken, generation, width, height, duration_ms, taken_at, time_read, clip_offset,
                    clip_length, sha256, hashed_at)
                VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
            )
        private val update =
            connection.prepare(
                """
                UPDATE phone_files SET mime_type = ?, folder = ?, name = ?, stem = ?, companion = ?, size = ?,
                    modified = ?, media_taken = ?, generation = ?, width = ?, height = ?, duration_ms = ?
                WHERE key = ?
                """,
            )

        fun put(
            item: MediaItem,
            seen: Seen?,
            read: Read?,
        ) {
            val stem = item.name.substringBeforeLast('.')
            val companion = item.mimeType in COMPANIONS
            if (seen == null) {
                insert.again(
                    next--,
                    item.key.volume,
                    item.key.id,
                    item.kind == MediaKind.VIDEO,
                    item.mimeType,
                    item.folder,
                    item.name,
                    stem,
                    companion,
                    item.size,
                    item.modifiedSeconds,
                    item.takenMillis,
                    item.generation,
                    item.width,
                    item.height,
                    item.durationMs,
                    read?.facts?.takenAt ?: guess(item),
                    read != null,
                    read?.facts?.clip?.offset,
                    read?.facts?.clip?.length,
                    read?.hash,
                    read?.hashedAt,
                )
                return
            }
            update.again(
                item.mimeType,
                item.folder,
                item.name,
                stem,
                companion,
                item.size,
                item.modifiedSeconds,
                item.takenMillis,
                item.generation,
                item.width,
                item.height,
                item.durationMs,
                seen.key,
            )
            if (!edited(item, seen)) return
            connection.run(
                """
                UPDATE phone_files SET taken_at = ?, time_read = ?, clip_offset = ?, clip_length = ?, sha256 = ?,
                    hashed_at = ?
                WHERE key = ?
                """,
                read?.facts?.takenAt ?: guess(item),
                read != null,
                read?.facts?.clip?.offset,
                read?.facts?.clip?.length,
                read?.hash,
                read?.hashedAt,
                seen.key,
            )
            connection.detach(seen.key)
            next = newFileKey(connection)
        }

        /** Times count in seconds, so a change right after the file was read may leave size and time as they were. */
        private fun edited(
            item: MediaItem,
            seen: Seen,
        ): Boolean {
            val racy =
                seen.hashedAt != null &&
                    (item.generation != seen.generation || item.generation == NO_GENERATION) &&
                    item.modifiedSeconds * MILLIS >= seen.hashedAt - RACY_MILLIS
            return racy || item.size != seen.size || item.modifiedSeconds != seen.modified
        }

        override fun close() = listOf(insert, update).forEach { it.close() }
    }

    private companion object {
        /** New files that are read before they are shown, which takes some milliseconds each. */
        const val AT_ONCE = 30
        const val LOOK = 1024
        const val BATCH = 32
        const val MILLIS = 1000
        const val RACY_MILLIS = 2000

        val HEARING = 100.milliseconds

        /** Between two times that whoever reads the timeline hears of what files say. */
        val PAUSE = 2.seconds

        /** Storage answers a few at a time fastest. */
        val FILES: CoroutineDispatcher = Dispatchers.IO.limitedParallelism(4)

        /** What a camera writes next to a photo of the same name: the RAW and an iPhone's clip. */
        val COMPANIONS =
            setOf(
                "image/x-adobe-dng",
                "image/x-canon-cr2",
                "image/x-canon-cr3",
                "image/x-nikon-nef",
                "image/x-sony-arw",
                "image/x-fuji-raf",
                "image/x-olympus-orf",
                "image/x-panasonic-rw2",
                "image/x-samsung-srw",
                "video/quicktime",
            )

        /** Remembers the content of a file and joins it with the asset that has it. */
        fun SQLiteConnection.know(
            key: Long,
            hash: ByteArray?,
            readAt: Long,
        ) {
            run("UPDATE phone_files SET sha256 = ?, hashed_at = ? WHERE key = ?", hash, readAt, key)
            run(
                """
                UPDATE phone_files SET asset_key = (
                    SELECT asset_key FROM resources r WHERE r.sha256 = phone_files.sha256 LIMIT 1) WHERE key = ?
                """,
                detach(key),
            )
        }

        suspend fun <T, R> List<T>.parallel(read: suspend (T) -> R): List<R> =
            coroutineScope { map { async(FILES) { read(it) } }.awaitAll() }

        const val WITH_ENTRY =
            """
            f.asset_key IS NULL AND f.key IN (
                SELECT ?1
                UNION SELECT c.key FROM phone_files e JOIN phone_files c ON c.sha256 = e.sha256 WHERE e.key = ?1
                UNION SELECT c.key FROM phone_files e JOIN phone_files c
                    ON c.stem = e.stem AND c.folder = e.folder AND c.volume = e.volume AND c.companion = 1
                    WHERE e.key = ?1 AND e.companion = 0 AND e.is_video = 0)
            """

        const val WITH_RESOURCE = "f.asset_key = ? AND f.sha256 = (SELECT sha256 FROM resources WHERE id = ?)"

        const val CLIP_NEXT_TO =
            """
            f.companion = 1 AND f.is_video = 1 AND EXISTS (
                SELECT 1 FROM phone_files p WHERE p.key = ? AND p.companion = 0 AND p.stem = f.stem
                    AND p.folder = f.folder AND p.volume = f.volume)
            """

        fun SQLiteConnection.files(
            condition: String,
            vararg values: Any?,
        ): List<PhoneFile> =
            query(
                """
                SELECT f.volume, f.media_id, f.is_video, f.mime_type, f.folder, f.name, f.size, f.modified, f.taken_at,
                    f.width, f.height, f.duration_ms, f.clip_offset, f.clip_length
                FROM phone_files f JOIN phone_volumes v ON v.name = f.volume AND v.mounted = 1 WHERE $condition
                """,
                *values,
            ) { row ->
                PhoneFile(
                    media = MediaKey(row.getText(0), row.getLong(1)),
                    kind = kindOf(row, 2),
                    mimeType = row.textOrNull(3),
                    folder = row.getText(4),
                    name = row.getText(5),
                    size = row.getLong(6),
                    modifiedSeconds = row.getLong(7),
                    takenAt = row.getLong(8),
                    width = row.intOrNull(9),
                    height = row.intOrNull(10),
                    durationMs = row.longOrNull(11),
                    clip = row.longOrNull(12)?.let { Clip(it, row.getLong(13)) },
                )
            }
    }
}

/** The columns of a file `f` that [phoneItem] reads. */
internal const val PHONE_ITEM =
    """
    SELECT f.volume, f.media_id, f.is_video, f.folder, f.name, f.size, f.modified, f.media_taken, f.generation,
        f.mime_type, f.width, f.height, f.duration_ms
    """

/** How many columns [PHONE_ITEM] has. */
internal const val PHONE_ITEM_COLUMNS = 13

internal fun phoneItem(row: SQLiteStatement) =
    MediaItem(
        key = MediaKey(row.getText(0), row.getLong(1)),
        kind = kindOf(row, 2),
        folder = row.getText(3),
        name = row.getText(4),
        size = row.getLong(5),
        modifiedSeconds = row.getLong(6),
        takenMillis = row.longOrNull(7),
        addedSeconds = 0,
        generation = row.getLong(8),
        mimeType = row.textOrNull(9),
        width = row.intOrNull(10),
        height = row.intOrNull(11),
        durationMs = row.longOrNull(12),
    )

internal fun kindOf(
    row: SQLiteStatement,
    column: Int,
) = if (row.getLong(column) == 1L) MediaKind.VIDEO else MediaKind.PHOTO
