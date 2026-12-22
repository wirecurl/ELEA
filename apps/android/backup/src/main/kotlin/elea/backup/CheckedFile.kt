package elea.backup

import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import okio.BufferedSink
import java.io.Closeable
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest

/** The file is not, or no longer, what was hashed: it changed, shrank, grew or could not be read. */
internal class FileChanged(
    cause: IOException? = null,
) : IOException("the file is not what was hashed", cause)

/**
 * Hands out a file's bytes in order and holds its last ones back until all of them match [sha256], so a file that
 * changes while it is uploaded never arrives whole.
 */
internal class CheckedFile(
    private val input: InputStream,
    val size: Long,
    private val sha256: String,
) : Closeable by input {
    private val digest = MessageDigest.getInstance("SHA-256")
    private val buffer = ByteArray(BUFFER)

    var position: Long = 0
        private set

    /** Reads over what the server already has. */
    suspend fun skipTo(offset: Long) {
        while (position < offset) {
            currentCoroutineContext().ensureActive()
            next(offset - position)
        }
    }

    fun write(
        sink: BufferedSink,
        count: Long,
        onProgress: (Long) -> Unit,
    ) {
        val end = position + count
        while (position < end) {
            val read = next(end - position)
            sink.write(buffer, 0, read)
            onProgress(position)
        }
    }

    private fun next(limit: Long): Int {
        try {
            val read = input.read(buffer, 0, minOf(limit, buffer.size.toLong()).toInt())
            if (read < 0) throw FileChanged()
            digest.update(buffer, 0, read)
            position += read
            if (position == size && (input.read() >= 0 || digest.digest().hex() != sha256)) throw FileChanged()
            return read
        } catch (e: FileChanged) {
            throw e
        } catch (e: IOException) {
            throw FileChanged(e)
        }
    }
}

internal class Hashed(
    val sha256: String,
    val size: Long,
)

/** Reads the stream to its end; [onChunk] may throw to stop it. */
internal inline fun InputStream.hashed(onChunk: () -> Unit): Hashed {
    val digest = MessageDigest.getInstance("SHA-256")
    val buffer = ByteArray(BUFFER)
    var size = 0L
    while (true) {
        onChunk()
        val read = read(buffer)
        if (read < 0) return Hashed(digest.digest().hex(), size)
        digest.update(buffer, 0, read)
        size += read
    }
}

internal fun ByteArray.hex(): String = joinToString("") { "%02x".format(it) }

internal const val BUFFER = 128 * 1024
