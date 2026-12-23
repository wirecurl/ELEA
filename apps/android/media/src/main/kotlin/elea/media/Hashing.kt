package elea.media

import java.io.InputStream
import java.security.MessageDigest

/** The SHA-256 of an item of the media store as it was with this size and time. */
public class FileHash(
    public val key: MediaKey,
    public val size: Long,
    public val modifiedSeconds: Long,
    /** Lower-case hex. */
    public val sha256: String,
    public val readAtMillis: Long,
)

/** The SHA-256 of a file, as lower-case hex, and its bytes. */
public class Hashed(
    public val sha256: String,
    public val size: Long,
)

/** Reads the stream to its end; [onChunk] may throw to stop it. */
public inline fun InputStream.hashed(onChunk: () -> Unit): Hashed {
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

public fun ByteArray.hex(): String = joinToString("") { "%02x".format(it) }

/** Bytes to read of a file at a time. */
public const val BUFFER: Int = 128 * 1024
