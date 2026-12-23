package elea.backup

import elea.media.BUFFER
import elea.media.HEAD
import elea.media.MediaKind
import elea.media.hex
import elea.media.mediaKind
import kotlinx.serialization.Serializable
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest
import java.util.UUID

/** A photo or video another app handed over, in a copy of the app's own. */
public class SharedFile(
    /** Random, and all there is in the name of the copy. */
    internal val id: String,
    public val kind: MediaKind,
    /** What the other app calls it, fit to be shown. */
    public val name: String,
    public val size: Long,
    public val sha256: String,
)

/** What came of copying a file of another app. */
public sealed interface Taken {
    public class Copied(
        public val file: SharedFile,
    ) : Taken

    public enum class Refused : Taken {
        /** Neither a photo nor a video, whatever the other app says. */
        NOT_MEDIA,
        UNREADABLE,

        /** The phone would be all but full. */
        NO_SPACE,
    }
}

/** Where shared files go. */
@Serializable
public data class ShareTarget(
    /** To the shared library rather than the user's own. */
    val toShared: Boolean = false,
    val albums: List<TargetAlbum> = emptyList(),
)

@Serializable
public data class TargetAlbum(
    val id: String,
    /** The name of one so new that the server may not know it yet. */
    val newName: String? = null,
)

/** The copies of what other apps handed over, in a directory that holds nothing else. */
internal class Copies(
    private val directory: File,
    private val freeBytes: () -> Long = directory::getUsableSpace,
) {
    fun open(id: String): InputStream = FileInputStream(directory.resolve(id))

    fun has(id: String): Boolean = directory.resolve(id).exists()

    fun delete(id: String) {
        directory.resolve(id).delete()
    }

    /** Deletes all but those with these [ids]. */
    fun keepOnly(ids: Set<String>) =
        directory
            .list()
            .orEmpty()
            .filter { it !in ids }
            .forEach(::delete)

    /** Copies [source], which its app calls [name]; [onChunk] may throw to stop it. */
    fun take(
        name: String?,
        source: InputStream,
        onChunk: () -> Unit,
    ): Taken {
        val id = UUID.randomUUID().toString()
        var taken: Taken = Taken.Refused.UNREADABLE
        try {
            taken = copy(id, name, source, onChunk)
        } catch (_: IOException) {
            if (isFull()) taken = Taken.Refused.NO_SPACE
        } finally {
            if (taken !is Taken.Copied) delete(id)
        }
        return taken
    }

    private fun copy(
        id: String,
        name: String?,
        source: InputStream,
        onChunk: () -> Unit,
    ): Taken {
        val buffer = ByteArray(BUFFER)
        var read = 0
        while (read < HEAD) {
            val more = source.read(buffer, read, buffer.size - read)
            if (more < 0) break
            read += more
        }
        if (read == 0) return Taken.Refused.UNREADABLE
        val kind = mediaKind(buffer.copyOf(minOf(read, HEAD))) ?: return Taken.Refused.NOT_MEDIA
        val digest = MessageDigest.getInstance("SHA-256")
        var size = 0L
        directory.mkdirs()
        FileOutputStream(directory.resolve(id)).use { copy ->
            while (read >= 0) {
                onChunk()
                if (isFull()) return Taken.Refused.NO_SPACE
                copy.write(buffer, 0, read)
                digest.update(buffer, 0, read)
                size += read
                read = source.read(buffer)
            }
            copy.fd.sync()
        }
        return Taken.Copied(SharedFile(id, kind, displayName(name, kind), size, digest.digest().hex()))
    }

    private fun isFull() = freeBytes() < RESERVE

    private companion object {
        /** What stays free, so that the phone and the app's own records go on working. */
        const val RESERVE = 200L * 1024 * 1024
    }
}

/** The last component of what another app calls a file, without what would garble a line of text. */
internal fun displayName(
    name: String?,
    kind: MediaKind,
): String {
    val last = name.orEmpty().substringAfterLast('/').substringAfterLast('\\')
    val shown = last.filterNot { it.isISOControl() || it.category in UNSEEN }.trim().take(LONGEST_NAME)
    return shown.takeUnless { it.isEmpty() || it == "." || it == ".." } ?: kind.name.lowercase()
}

/** Among them the marks that turn the direction of text, which can make `gpj.exe` of `exe.jpg`. */
private val UNSEEN = setOf(CharCategory.FORMAT, CharCategory.LINE_SEPARATOR, CharCategory.PARAGRAPH_SEPARATOR)
private const val LONGEST_NAME = 200
