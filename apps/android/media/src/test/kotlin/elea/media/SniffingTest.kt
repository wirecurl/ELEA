package elea.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SniffingTest {
    private fun bytes(text: String) = text.toByteArray(Charsets.ISO_8859_1)

    @Test
    fun `knows photos by their first bytes`() {
        for (head in listOf(
            "ÿØÿá",
            "\u0089PNG\r\n\u001A\n",
            "GIF89a",
            "RIFF1234WEBPVP8 ",
            "\u0000\u0000\u0000\u0018ftypheic",
            "\u0000\u0000\u0000 ftypavif",
            "\u0000\u0000\u0000\u0018ftypcrx ",
            "II*\u0000\u0008",
            "MM\u0000*",
            "FUJIFILMCCD-RAW ",
        )) {
            assertEquals(head, MediaKind.PHOTO, mediaKind(bytes(head)))
        }
    }

    @Test
    fun `knows videos by their first bytes`() {
        for (head in listOf(
            "\u0000\u0000\u0000 ftypisom",
            "\u0000\u0000\u0000\u0014ftypqt  ",
            "\u0000\u0000\u0000\u0018ftyp3gp4",
            "\u0000\u0000\u0000\u0008wide",
            "\u001AEß£",
            "RIFF1234AVI LIST",
        )) {
            assertEquals(head, MediaKind.VIDEO, mediaKind(bytes(head)))
        }
    }

    @Test
    fun `takes nothing else for either`() {
        for (head in listOf(
            "",
            "ÿ",
            "%PDF-1.7",
            "PK\u0003\u0004",
            "<svg xmlns=",
            "RIFF1234WAVEfmt ",
            "\u0000\u0000\u0000 ftypM4A ",
            "\u0000\u0000\u0000 ftyp",
            "\u0000\u0000\u0000 ftyphe",
            "photo.jpg",
        )) {
            assertNull(head, mediaKind(bytes(head)))
        }
    }
}
