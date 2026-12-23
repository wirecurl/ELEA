package elea.media

import java.io.FileNotFoundException
import java.io.InputStream
import java.util.concurrent.CopyOnWriteArrayList

public const val PRIMARY: String = "external_primary"

public class Clock(
    public var millis: Long = 1_700_000_000_000,
) : () -> Long {
    override fun invoke(): Long = millis
}

/** A phone whose camera, gallery and file manager the tests play. */
public class FakePhone(
    private val clock: Clock,
) : MediaIndex {
    private class Stored(
        val item: MediaItem,
        val bytes: ByteArray,
    )

    private val files = mutableMapOf<MediaKey, Stored>()
    private val facts = mutableMapOf<MediaKey, MediaFacts>()
    private var nextId = 1L
    public var generation: Long = 1L
    public var version: String = "1"
    public var generations: Boolean = true
    public var access: MediaAccess = MediaAccess(Access.ALL, Access.ALL, locations = true)
    public var mounted: List<String> = listOf(PRIMARY)
    public val favourites: MutableSet<MediaKey> = mutableSetOf()

    /** Called with a file when it is opened; may change the phone, as if that happened while it is read. */
    public var onOpen: (MediaKey) -> Unit = {}
    public val opened: MutableList<MediaKey> = CopyOnWriteArrayList()

    public fun add(
        name: String,
        bytes: ByteArray = name.encodeToByteArray(),
        kind: MediaKind = MediaKind.PHOTO,
        folder: String = CAMERA_FOLDER,
        volume: String = PRIMARY,
        addedSeconds: Long = clock.millis / 1000,
        taken: Long? = null,
        mimeType: String? = null,
        clip: Clip? = null,
    ): MediaKey {
        val key = MediaKey(volume, nextId++)
        val item =
            MediaItem(
                key,
                kind,
                folder,
                name,
                bytes.size.toLong(),
                modifiedSeconds = addedSeconds,
                takenMillis = null,
                addedSeconds,
                ++generation,
                mimeType,
                width = 4000,
                height = 3000,
            )
        files[key] = Stored(item, bytes)
        facts[key] = MediaFacts(taken, clip)
        return key
    }

    /** Edited in place, or with the same [bytes] touched otherwise, such as marked as a favourite. */
    public fun change(
        key: MediaKey,
        bytes: ByteArray? = null,
        modifiedSeconds: Long? = null,
        folder: String? = null,
        name: String? = null,
        clip: Clip? = null,
    ) {
        if (bytes != null) facts[key] = facts.getValue(key).copy(clip = clip)
        val old = files.getValue(key)
        val item = old.item
        files[key] =
            Stored(
                item.copy(
                    size = bytes?.size?.toLong() ?: item.size,
                    modifiedSeconds = modifiedSeconds ?: item.modifiedSeconds,
                    folder = folder ?: item.folder,
                    name = name ?: item.name,
                    generation = ++generation,
                ),
                bytes ?: old.bytes,
            )
    }

    /** Other bytes, without the media store noticing. */
    public fun rot(
        key: MediaKey,
        bytes: ByteArray,
    ) {
        files[key] = Stored(files.getValue(key).item, bytes)
    }

    public fun delete(key: MediaKey) {
        files.remove(key)
        generation++
    }

    /** The media store lost its database and scanned everything again: other ids, another version. */
    public fun reset() {
        val kept = files.values.toList().reversed()
        files.clear()
        nextId = 1
        val moved = mutableMapOf<MediaKey, MediaFacts>()
        for (stored in kept) {
            val key = MediaKey(stored.item.key.volume, nextId++)
            files[key] = Stored(stored.item.copy(key = key, generation = ++generation), stored.bytes)
            facts.remove(stored.item.key)?.let { moved[key] = it }
        }
        facts.putAll(moved)
        version += "1"
    }

    public fun key(name: String): MediaKey =
        files.values
            .single { it.item.name == name }
            .item.key

    public fun modifiedSeconds(key: MediaKey): Long = files.getValue(key).item.modifiedSeconds

    override fun access(): MediaAccess = access

    override fun volumes(): List<Volume> = mounted.map { Volume(it, version, if (generations) generation else null) }

    override fun items(
        volume: Volume,
        folders: Set<String>,
        after: Long?,
    ): List<MediaItem> =
        files.values
            .map { it.item }
            .filter { it.key.volume == volume.name && it.folder in folders && it.generation > (after ?: -1) }
            .map { if (generations) it else it.copy(generation = NO_GENERATION) }

    override fun ids(
        volume: Volume,
        folders: Set<String>,
    ): Set<Long> = items(volume, folders).map { it.key.id }.toSet()

    override fun favourites(volume: Volume): Set<MediaKey> = favourites.filter { it.volume == volume.name }.toSet()

    override fun folders(): List<Folder> =
        files.values.groupBy { it.item.folder }.map { (path, stored) ->
            val photos = stored.count { it.item.kind == MediaKind.PHOTO }
            Folder(path, photos, stored.size - photos)
        }

    override fun open(
        key: MediaKey,
        kind: MediaKind,
        locations: Boolean,
    ): InputStream {
        opened += key
        val stored = files[key] ?: throw FileNotFoundException()
        onOpen(key)
        val text = stored.bytes
        return (if (locations) text else blanked(text)).inputStream()
    }

    override fun facts(
        key: MediaKey,
        kind: MediaKind,
        locations: Boolean,
    ): MediaFacts {
        open(key, kind, locations)
        return facts.getValue(key)
    }

    public companion object {
        /** What Android makes of a file for an app without the permission; an upper-case G stands for the position. */
        public fun blanked(bytes: ByteArray): ByteArray =
            ByteArray(bytes.size) { if (bytes[it] == 'G'.code.toByte()) 0 else bytes[it] }
    }
}
