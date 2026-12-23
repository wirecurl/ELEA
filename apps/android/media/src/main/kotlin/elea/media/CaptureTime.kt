package elea.media

import java.time.DateTimeException
import java.time.Instant
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset

/*
 * When a photo or video was taken, as `crates/media/src/capture_time.rs` of the server derives it from the same file.
 * Both must agree, or a photo would move in the timeline once it is backed up. Times are the wall clock where it was
 * taken, in milliseconds as if that were UTC.
 */

/** What the EXIF and XMP of a photo say, each tag by its name there. */
internal class PhotoTags(
    val exif: (String) -> String?,
    val xmp: String?,
)

/** The time in a photo; null when it has none. */
internal fun takenAt(tags: PhotoTags): Long? {
    fun exif(
        tag: String,
        subseconds: String,
    ) = tags.exif(tag)?.let { parseTime(it, tags.exif(subseconds)) }

    fun xmp(tag: String) = tags.xmp?.let { property(it, tag) }?.let { parseTime(it) }
    return exif("DateTimeOriginal", "SubSecTimeOriginal")
        ?: xmp("exif:DateTimeOriginal")
        ?: xmp("photoshop:DateCreated")
        ?: exif("DateTimeDigitized", "SubSecTimeDigitized")
        ?: xmp("xmp:CreateDate")
}

/**
 * The time in a video; null when it has none. QuickTime states it in UTC. For a video with a position the server takes
 * the time zone there, which the phone cannot look up: [zone], its own, is the closest it knows.
 */
internal fun takenAt(
    video: VideoTags,
    zone: ZoneId,
): Long? {
    video.creationDate?.let { parseTime(it) }?.let { return it }
    val created = video.createdSeconds ?: return null
    val offset = if (video.hasPosition) zone.rules.getOffset(Instant.ofEpochSecond(created)) else ZoneOffset.UTC
    return (created + offset.totalSeconds) * MILLIS
}

/** The time the server gives a file that does not say when it was taken: the media store's, sent along in UTC. */
public val MediaItem.withoutTags: Long get() = Math.floorDiv(createdMillis, MILLIS) * MILLIS

/** The best guess at when it was taken before the file itself was read. */
public fun MediaItem.guessed(zone: ZoneId): Long {
    val taken = takenMillis
    if (taken == null || kind == MediaKind.VIDEO) return withoutTags
    return taken + zone.rules.getOffset(Instant.ofEpochMilli(taken)).totalSeconds * MILLIS
}

private const val MILLIS = 1000L

private val TIME =
    Regex(
        """(\d{4})[:-](\d{2})[:-](\d{2})[ T](\d{2}):(\d{2})(?::(\d{2}))?(?:\.(\d+))?""" +
            """(?:\s*(?:Z|[+-](?:[01]\d|2[0-5])(?::?[0-5]\d)?)\s*)?""",
    )

/**
 * Reads a date with a time as EXIF, XMP and QuickTime write it. The offset is left aside, the wall clock is what
 * counts. Null for what is no time, such as the zeros of a camera whose clock was never set.
 */
internal fun parseTime(
    text: String,
    subseconds: String? = null,
): Long? {
    val parts = TIME.matchEntire(text.trim { it.isWhitespace() || it == '\u0000' })?.groupValues?.drop(1) ?: return null
    val (year, month, day, hour, minute) = parts
    if (year.toInt() == 0) return null
    val second = parts[5].ifEmpty { "0" }
    val fraction = parts[6].ifEmpty { subseconds.orEmpty().trim().takeWhile { it in '0'..'9' } }
    return try {
        LocalDateTime
            .of(year.toInt(), month.toInt(), day.toInt(), hour.toInt(), minute.toInt(), second.toInt())
            .toEpochSecond(ZoneOffset.UTC) * MILLIS + fraction.take(3).padEnd(3, '0').toLong()
    } catch (_: DateTimeException) {
        null
    }
}

/** The value of an XMP property, which is written as an attribute or as an element. */
private fun property(
    xmp: String,
    name: String,
): String? {
    val quoted = Regex.escape(name)
    val found = Regex("""[\s]$quoted\s*=\s*["']([^"']*)["']|<$quoted[^>]*>([^<]*)</$quoted>""").find(xmp) ?: return null
    return found.groupValues.drop(1).firstOrNull { it.isNotEmpty() }
}
