package elea.media

import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.channels.SeekableByteChannel

/*
 * The video inside a motion photo: Google's Motion Photo and MicroVideo formats and Samsung's trailer, found as
 * `crates/media/src/motion.rs` of the server finds it. The metadata and trailers only say where to look; a clip counts
 * once an MP4 was found there, complete and within the file.
 */

/** Where the video lies inside a motion photo's file, in bytes. */
public data class Clip(
    val offset: Long,
    val length: Long,
)

/** The video inside the photo [file], whose metadata includes [xmp]; null when there is none. */
internal fun findClip(
    file: SeekableByteChannel,
    xmp: String?,
): Clip? {
    // The format reserves 0 for photos that must not play although they may still hold a video.
    val isOff = xmp?.let { property(it, "MotionPhoto") }?.toDoubleOrNull()?.let { it <= 0 } == true
    if (isOff) return null
    val places =
        sequence {
            yield(videoBox(file))
            yield(samsungTrailer(file))
            xmp?.let(::distancesFromEnd)?.forEach { yield(file.size() - it until file.size()) }
        }
    return places.filterNotNull().firstNotNullOfOrNull { mp4(file, it.first, it.last + 1) }
}

/** How far before the end of the file the XMP says the video begins. */
private fun distancesFromEnd(xmp: String): List<Long> =
    listOfNotNull(containerDistance(xmp), property(xmp, "MicroVideoOffset")?.toLongOrNull()).filter { it > 0 }

/** The lengths of the container's items from the video on. */
private fun containerDistance(xmp: String): Long? {
    val items = xmp.split("<rdf:li").filter { property(it, "Semantic") != null }
    val video = items.indexOfLast { property(it, "Semantic") == "MotionPhoto" }
    if (video < 0) return null
    var distance = 0L
    for (item in items.drop(video)) {
        val length = property(item, "Length")?.toLongOrNull() ?: return null
        if (length < 0 || length > Long.MAX_VALUE - distance) return null
        distance += length
    }
    return distance
}

/** The value of a property, whatever its prefix, which is written as an attribute or as an element. */
private fun property(
    xmp: String,
    name: String,
): String? {
    val found = Regex("""[\s<][\w.-]+:$name(?:\s*=\s*["']([^"']*)["']|\s*>([^<]*)<)""").find(xmp) ?: return null
    return found.groupValues
        .drop(1)
        .firstOrNull { it.isNotEmpty() }
        ?.trim()
}

/** Boxes at the top level of an MP4. Anything else ends the clip: Samsung's trailer follows it directly. */
private val MP4_BOXES =
    setOf(
        "ftyp",
        "moov",
        "mdat",
        "moof",
        "mfra",
        "free",
        "skip",
        "wide",
        "sidx",
        "styp",
        "emsg",
        "meta",
        "udta",
        "uuid",
        "pdin",
        "prft",
    )

// These bound the reads a crafted file can cause.
private const val MOST_BOXES = 4096
private const val LARGEST_START = 1024
private const val LARGEST_DIRECTORY = 0x10000L

/** The MP4 that begins at [start] and lies before [end], without what follows it there. */
private fun mp4(
    file: SeekableByteChannel,
    start: Long,
    end: Long,
): Clip? {
    if (start <= 0 || end > file.size()) return null
    val boxes = Boxes(file, start, end)
    var hasIndex = false
    var hasMedia = false
    var at = start
    repeat(MOST_BOXES) {
        val next = boxes.at(at)?.takeIf { it.type in MP4_BOXES && (at == start) == (it.type == "ftyp") }
        if (next == null) return if (hasIndex && hasMedia) Clip(start, at - start) else null
        if (next.end > end || (at == start && next.end - at > LARGEST_START)) return null
        if (next.type == "moov") hasIndex = true
        if (next.type == "mdat" || next.type == "moof") hasMedia = true
        at = next.end
    }
    return null
}

/** The content of the box a HEIC or AVIF motion photo keeps its video in. */
private fun videoBox(file: SeekableByteChannel): LongRange? {
    val boxes = Boxes(file, 0, file.size()).all().take(MOST_BOXES)
    if (boxes.firstOrNull()?.type != "ftyp") return null
    return boxes.firstOrNull { it.type == "mpvd" }?.let { it.start until it.end }
}

/**
 * The video of Samsung's trailer, whose directory ends the file: `SEFH`, a version and the number of entries of 12
 * bytes, then its length and `SEFT`. Entries count their offset back from the directory.
 */
private fun samsungTrailer(file: SeekableByteChannel): LongRange? {
    var end = file.size()
    // Sound recorded with the photo adds a block of its own behind the directory: its length, `QDIO` and `BS`.
    file.little(end - 10, 10)?.takeIf { it.has(4, "QDIOBS") }?.let { end -= it.unsigned(0) + 10 }
    val length = file.little(end - 8, 8)?.takeIf { it.has(4, "SEFT") }?.unsigned(0) ?: return null
    if (length !in 12..<LARGEST_DIRECTORY) return null
    val start = end - 8 - length
    val directory = file.little(start, length.toInt())?.takeIf { it.has(0, "SEFH") } ?: return null
    val entries = minOf(directory.unsigned(8), length / 12 - 1).toInt()
    for (entry in 12..entries * 12 step 12) {
        // The video's type, 0x0a30.
        if (directory.getInt(entry) == 0x0a300000) {
            return samsungVideo(file, start, directory.unsigned(entry + 4), directory.unsigned(entry + 8))
        }
    }
    return null
}

/**
 * The video of a trailer block: 4 bytes with its type, the length of its name, the name and the data, which in a HEIC
 * only points to the video box.
 */
private fun samsungVideo(
    file: SeekableByteChannel,
    directory: Long,
    back: Long,
    size: Long,
): LongRange? {
    if (size > back) return null
    val start = directory - back
    val name = file.little(start, 8)?.unsigned(4) ?: return null
    val data = start + 8 + name
    val end = start + size
    if (end - data == 12L) {
        val pointer = file.little(data, 12)?.takeIf { it.has(0, "mpv2") }?.order(ByteOrder.BIG_ENDIAN)
        if (pointer != null) return pointer.unsigned(4).let { it until it + pointer.unsigned(8) }
    }
    return (data until end).takeUnless { it.isEmpty() }
}

private fun SeekableByteChannel.little(
    at: Long,
    size: Int,
): ByteBuffer? = if (at < 0 || at > size() - size) null else read(at, size).order(ByteOrder.LITTLE_ENDIAN)

private fun ByteBuffer.unsigned(at: Int): Long = getInt(at).toLong() and 0xffffffffL

private fun ByteBuffer.has(
    at: Int,
    text: String,
): Boolean = limit() >= at + text.length && text.indices.all { get(at + it) == text[it].code.toByte() }
