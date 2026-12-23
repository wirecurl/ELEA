package elea.media

import java.io.EOFException
import java.nio.ByteBuffer
import java.nio.channels.SeekableByteChannel

/** The boxes MP4, QuickTime and HEIC files are made of, those of [file] from [start] to [end]. */
internal class Boxes(
    private val file: SeekableByteChannel,
    private val start: Long,
    private val end: Long,
) {
    inner class Box(
        val type: String,
        /** The type read as a number, which is how a value names its key. */
        val number: Int,
        val start: Long,
        /** Past the end of the boxes when the file was cut short. */
        val end: Long,
    ) {
        /** The boxes inside. */
        fun boxes(): Sequence<Box> = Boxes(file, start, end).all()

        /** The boxes inside of a `meta`, before which MP4, unlike QuickTime, has a version. */
        fun metaBoxes(): Sequence<Box> {
            val versioned = end - start >= 4 && file.read(start, 4).getInt() == 0
            return Boxes(file, if (versioned) start + 4 else start, end).all()
        }

        fun isBlank(): Boolean = head(LARGEST_LIST).array().none { it.toInt() != 0 }

        fun head(most: Int): ByteBuffer = file.read(start, minOf(end - start, most.toLong()).toInt())
    }

    fun find(type: String): Box? = all().firstOrNull { it.type == type }

    /** The boxes that are there whole, up to the first that is not. */
    fun all(): Sequence<Box> = generateSequence(at(start)) { at(it.end) }.takeWhile { it.end <= end }

    /** The box that begins at [at]; null when nothing there can be one. */
    fun at(at: Long): Box? {
        if (at > end - 8) return null
        val head = file.read(at, 8)
        val short = head.getInt(0).toLong() and 0xffffffffL
        val (header, size) =
            when (short) {
                0L -> 8 to end - at
                1L -> if (at <= end - 16) 16 to file.read(at + 8, 8).getLong() else return null
                else -> 8 to short
            }
        // From 2^63 on the size reads as negative.
        val past = size < 0 || size > end - at
        if (!past && size < header) return null
        val type = String(head.array(), 4, 4, Charsets.ISO_8859_1)
        return Box(type, head.getInt(4), at + header, if (past) Long.MAX_VALUE else at + size)
    }
}

/** The [size] bytes at [at]; throws an [EOFException] when the file does not have them. */
internal fun SeekableByteChannel.read(
    at: Long,
    size: Int,
): ByteBuffer {
    val bytes = ByteBuffer.allocate(size)
    position(at)
    while (bytes.hasRemaining()) if (read(bytes) < 0) throw EOFException()
    bytes.flip()
    return bytes
}
