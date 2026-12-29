package elea.store

import elea.media.BUFFER
import java.io.File
import java.io.IOException
import java.io.InputStream

/** A file from the server, and what it is if the server knows. */
public class SavedFile(
    public val file: File,
    public val mimeType: String?,
)

/** The phone cannot keep a file, most likely because it is full. */
public class NoRoom(
    cause: IOException,
) : Exception(cause)

/** A name the file system takes, whatever the server says; empty when nothing is left of it. */
public fun safeFileName(name: String): String =
    name
        .map { if (it == '/' || it == '\\' || it.isISOControl()) '_' else it }
        .joinToString("")
        .trim('.', ' ')
        .takeLast(80)

/** Writes what is [from] the server to [target], telling [onBytes] how much is there. */
internal fun copy(
    from: InputStream,
    target: File,
    onBytes: (Long) -> Unit,
) {
    val buffer = ByteArray(BUFFER)
    var written = 0L
    written { target.outputStream() }.use { to ->
        while (true) {
            val read = from.read(buffer)
            if (read < 0) break
            written { to.write(buffer, 0, read) }
            written += read
            onBytes(written)
        }
    }
}

/** Tells what goes wrong with the phone's storage from what goes wrong with the connection. */
private fun <T> written(write: () -> T): T =
    try {
        write()
    } catch (e: IOException) {
        throw NoRoom(e)
    }
