package elea.backup

import androidx.sqlite.driver.bundled.BundledSQLiteDriver
import java.io.FileNotFoundException
import java.io.InputStream
import java.security.MessageDigest

internal const val PRIMARY = "external_primary"

internal class Clock(
    var millis: Long = 1_700_000_000_000,
) : () -> Long {
    override fun invoke() = millis
}

internal fun record(
    clock: Clock,
    path: String = ":memory:",
) = Record(BundledSQLiteDriver(), path, clock)

internal fun sha256(bytes: ByteArray): String = MessageDigest.getInstance("SHA-256").digest(bytes).hex()

/** A phone whose camera, gallery and file manager the tests play. */
internal class FakePhone(
    private val clock: Clock,
) : MediaIndex {
    private class Stored(
        val item: MediaItem,
        val bytes: ByteArray,
    )

    private val files = mutableMapOf<MediaKey, Stored>()
    private var nextId = 1L
    var generation = 1L
    var version = "1"
    var generations = true
    var access = MediaAccess(Access.ALL, Access.ALL, locations = true)
    var mounted = listOf(PRIMARY)

    /** Called with a file when it is opened; may change the phone, as if that happened while it is read. */
    var onOpen: (MediaKey) -> Unit = {}
    val opened = mutableListOf<MediaKey>()

    fun add(
        name: String,
        bytes: ByteArray = name.encodeToByteArray(),
        kind: MediaKind = MediaKind.PHOTO,
        folder: String = CAMERA_FOLDER,
        volume: String = PRIMARY,
        addedSeconds: Long = clock.millis / 1000,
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
                createdMillis = addedSeconds * 1000,
                addedSeconds,
                ++generation,
            )
        files[key] = Stored(item, bytes)
        return key
    }

    /** Edited in place, or with the same [bytes] touched otherwise, such as marked as a favourite. */
    fun change(
        key: MediaKey,
        bytes: ByteArray? = null,
        modifiedSeconds: Long? = null,
        folder: String? = null,
        name: String? = null,
    ) {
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

    fun delete(key: MediaKey) {
        files.remove(key)
        generation++
    }

    /** The media store lost its database and scanned everything again: other ids, another version. */
    fun reset() {
        val kept = files.values.toList().reversed()
        files.clear()
        nextId = 1
        for (stored in kept) {
            val key = MediaKey(stored.item.key.volume, nextId++)
            files[key] = Stored(stored.item.copy(key = key, generation = ++generation), stored.bytes)
        }
        version += "1"
    }

    fun key(name: String): MediaKey =
        files.values
            .single { it.item.name == name }
            .item.key

    override fun access() = access

    override fun volumes() = mounted.map { Volume(it, version, if (generations) generation else null) }

    override fun items(
        volume: Volume,
        folders: Set<String>,
        after: Long?,
    ) = files.values
        .map { it.item }
        .filter { it.key.volume == volume.name && it.folder in folders && it.generation > (after ?: -1) }
        .map { if (generations) it else it.copy(generation = NO_GENERATION) }

    override fun ids(
        volume: Volume,
        folders: Set<String>,
    ) = items(volume, folders).map { it.key.id }.toSet()

    override fun folders() =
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

    companion object {
        /** What Android makes of a file for an app without the permission; an upper-case G stands for the position. */
        fun blanked(bytes: ByteArray) = ByteArray(bytes.size) { if (bytes[it] == 'G'.code.toByte()) 0 else bytes[it] }
    }
}
