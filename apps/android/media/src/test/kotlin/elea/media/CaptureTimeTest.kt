package elea.media

import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset

/** The cases of `crates/media/src/capture_time.rs`, which has to come to the same times. */
class CaptureTimeTest {
    private val berlin = ZoneId.of("Europe/Berlin")

    private fun at(text: String) = LocalDateTime.parse(text).toInstant(ZoneOffset.UTC).toEpochMilli()

    private fun photo(
        vararg exif: Pair<String, String>,
        xmp: String? = null,
    ) = takenAt(PhotoTags(exif.toMap()::get, xmp))

    private fun item(
        kind: MediaKind,
        takenMillis: Long?,
    ) = MediaItem(MediaKey("v", 1), kind, "", "", 1, modifiedSeconds = 1_700_000_000, takenMillis, 0, 0)

    @Test
    fun `reads times in the forms cameras write`() {
        val cases =
            mapOf(
                "2024:05:01 12:34:56" to "2024-05-01T12:34:56",
                "2024:05:01 12:34:56.05" to "2024-05-01T12:34:56.050",
                "2024:05:01 12:34:56+05:45" to "2024-05-01T12:34:56",
                "2024:05:01 12:34:56.123-03:30" to "2024-05-01T12:34:56.123",
                "2024:05:01 12:34:56Z" to "2024-05-01T12:34:56",
                "2024-05-01T12:34:56+0200" to "2024-05-01T12:34:56",
                "2024-05-01T12:34+02" to "2024-05-01T12:34:00",
                "  2024:05:01 12:34:56\u0000" to "2024-05-01T12:34:56",
                "2024:05:01 12:34:56.1234567891" to "2024-05-01T12:34:56.123",
                "0000:00:00 00:00:00" to null,
                "0000:01:01 00:00:00" to null,
                "    :  :     :  :  " to null,
                "2024:05:01" to null,
                "2024:02:30 10:00:00" to null,
                "2024:05:01 24:00:00" to null,
                "2024:05:01 12:34:56 junk" to null,
                "2024:05:01 12:34:56+05:75" to null,
                "2024:05:01 12:34:56+99:00" to null,
                "" to null,
            )
        cases.forEach { (text, expected) -> assertEquals(text, expected?.let(::at), parseTime(text)) }
    }

    @Test
    fun `a photo is placed by the camera's clock, whatever its offset`() {
        assertEquals(
            at("2024-03-31T02:30:00.050"),
            photo(
                "DateTimeOriginal" to "2024:03:31 02:30:00",
                "SubSecTimeOriginal" to "050 ",
                "OffsetTimeOriginal" to "+05:45",
            ),
        )
    }

    @Test
    fun `falls through what is no time to the next tag`() {
        val digitized = "DateTimeDigitized" to "2019:01:02 03:04:05"
        val zeroed = "DateTimeOriginal" to "0000:00:00 00:00:00"
        assertEquals(at("2019-01-02T03:04:05"), photo(zeroed, digitized))
        assertEquals(
            at("2018-01-01T10:00:00"),
            photo(zeroed, digitized, xmp = """<rdf:Description photoshop:DateCreated="2018-01-01T10:00:00+01:00"/>"""),
        )
        assertEquals(
            at("2017-01-01T10:00:00"),
            photo(xmp = "<xmp:CreateDate>2017-01-01T10:00:00</xmp:CreateDate>"),
        )
        assertEquals(null, photo(zeroed, "DateTime" to "2020:01:01 00:00:00"))
        assertEquals(null, photo(xmp = "<x/>"))
    }

    @Test
    fun `a video without a position stands at UTC, one with a position at the phone's clock`() {
        val seconds = at("2024-07-14T17:42:06") / 1000
        assertEquals(at("2024-07-14T17:42:06"), takenAt(VideoTags(seconds, null, hasPosition = false), berlin))
        assertEquals(at("2024-07-14T19:42:06"), takenAt(VideoTags(seconds, null, hasPosition = true), berlin))
        assertEquals(
            at("2024-07-14T10:42:06"),
            takenAt(VideoTags(seconds, "2024-07-14T10:42:06-0700", hasPosition = true), berlin),
        )
        assertEquals(null, takenAt(VideoTags(null, null, hasPosition = true), berlin))
    }

    @Test
    fun `before its file is read, a photo is where its date is on the phone's clock`() {
        val taken = at("2024-07-14T17:42:06") + 7
        assertEquals(taken + 7_200_000, item(MediaKind.PHOTO, taken).guessed(berlin))
        assertEquals(taken - 7, item(MediaKind.VIDEO, taken).guessed(berlin))
        assertEquals(1_700_000_000_000, item(MediaKind.PHOTO, null).guessed(berlin))
    }

    @Test
    fun `a file without a date stands at whole seconds of the media store's, as the upload tells the server`() {
        assertEquals(1_600_000_000_000, item(MediaKind.PHOTO, 1_600_000_000_999).withoutTags)
        assertEquals(-1_000, item(MediaKind.PHOTO, -1).withoutTags)
    }
}
