package elea.media

import java.io.EOFException
import java.nio.ByteBuffer
import java.nio.channels.SeekableByteChannel

/** What the header of an MP4 or QuickTime file says about its origin. */
internal class VideoTags(
    /** When it was made, in seconds since 1970; null when the camera did not know. */
    val createdSeconds: Long?,
    /** Apple's date with the wall clock where it was filmed. */
    val creationDate: String?,
    val hasPosition: Boolean,
)

/**
 * Reads the boxes of the header, wherever in the file it lies, and skips over the pictures and sound. Null for a file
 * that is no MP4. Android's own reader takes many times as long and leaves out Apple's date.
 */
internal fun readVideoTags(file: SeekableByteChannel): VideoTags? {
    val movie = Boxes(file, 0, file.size()).find("moov") ?: return null
    var created: Long? = null
    var creationDate: String? = null
    var hasPosition = false
    movie.boxes().forEach { box ->
        when (box.type) {
            "mvhd" -> {
                created = createdSeconds(box.head(HEADER_BYTES))
            }

            "udta" -> {
                // Android's cameras write the first, 3GPP phones the second. Android may have blanked it.
                val positions = box.boxes().filter { it.type == "©xyz" || it.type == "loci" }
                if (positions.any { !it.isBlank() }) hasPosition = true
            }

            "meta" -> {
                val values = appleValues(box)
                creationDate = values["com.apple.quicktime.creationdate"]
                if ("com.apple.quicktime.location.ISO6709" in values) hasPosition = true
            }
        }
    }
    return VideoTags(created, creationDate, hasPosition)
}

private const val HEADER_BYTES = 12

/** The start of 1970 in QuickTime's time, which counts from 1904. */
private const val EPOCH_1904 = 2_082_844_800L

private fun createdSeconds(header: ByteBuffer): Long? {
    if (header.remaining() < HEADER_BYTES) return null
    val wide = header.get(0).toInt() == 1
    val written = if (wide) header.getLong(4) else header.getInt(4).toLong() and 0xffffffffL
    return when {
        written <= 0 -> null

        // Some phones count from 1970, which the server's reader tells by the same rule.
        written < EPOCH_1904 -> written

        else -> written - EPOCH_1904
    }
}

/** Apple's metadata: a list of names, and a list of values that refer to them by number. */
private fun appleValues(meta: Boxes.Box): Map<String, String> {
    val names = ArrayList<String>()
    val values = HashMap<Int, String>()
    meta.metaBoxes().forEach { box ->
        when (box.type) {
            "keys" -> {
                val list = box.head(LARGEST_LIST)
                if (list.remaining() < 8) return@forEach
                list.position(8)
                while (list.remaining() >= 8) {
                    val size = list.getInt() - 8
                    list.getInt()
                    if (size !in 0..list.remaining()) return@forEach
                    names += list.text(size)
                }
            }

            "ilst" -> {
                box.boxes().forEach { item ->
                    val data = item.boxes().firstOrNull { it.type == "data" }?.head(LARGEST_LIST) ?: return@forEach
                    if (data.remaining() < 8) return@forEach
                    data.position(8)
                    values[item.number] = data.text(data.remaining())
                }
            }
        }
    }
    return names.withIndex().mapNotNull { (index, name) -> values[index + 1]?.let { name to it } }.toMap()
}

private const val LARGEST_LIST = 65_536

private fun ByteBuffer.text(size: Int): String = ByteArray(size).also(::get).decodeToString()

/** The boxes of [file] from [start] to [end]. */
private class Boxes(
    private val file: SeekableByteChannel,
    private val start: Long,
    private val end: Long,
) {
    inner class Box(
        val type: String,
        /** The type read as a number, which is how a value names its key. */
        val number: Int,
        val start: Long,
        val end: Long,
    ) {
        /** The boxes inside. */
        fun boxes(): Sequence<Box> = Boxes(file, start, end).all()

        /** The boxes inside of a `meta`, before which MP4, unlike QuickTime, has a version. */
        fun metaBoxes(): Sequence<Box> {
            val versioned = end - start >= 4 && read(start, 4).getInt() == 0
            return Boxes(file, if (versioned) start + 4 else start, end).all()
        }

        fun isBlank(): Boolean = head(LARGEST_LIST).array().none { it.toInt() != 0 }

        fun head(most: Int): ByteBuffer = read(start, minOf(end - start, most.toLong()).toInt())
    }

    fun find(type: String): Box? = all().firstOrNull { it.type == type }

    fun all(): Sequence<Box> =
        sequence {
            var at = start
            while (at + 8 <= end) {
                val head = read(at, 8)
                val short = head.getInt().toLong() and 0xffffffffL
                val number = head.getInt(4)
                val type = String(head.array(), 4, 4, Charsets.ISO_8859_1)
                val (header, size) =
                    when (short) {
                        0L -> 8 to end - at
                        1L -> if (at + 16 <= end) 16 to read(at + 8, 8).getLong() else return@sequence
                        else -> 8 to short
                    }
                if (size < header || size > end - at) return@sequence
                yield(Box(type, number, at + header, at + size))
                at += size
            }
        }

    private fun read(
        at: Long,
        size: Int,
    ): ByteBuffer {
        val bytes = ByteBuffer.allocate(size)
        file.position(at)
        while (bytes.hasRemaining()) if (file.read(bytes) < 0) throw EOFException()
        bytes.flip()
        return bytes
    }
}
