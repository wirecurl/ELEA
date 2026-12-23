package elea.backup

import elea.media.BUFFER
import elea.media.MediaKind
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.ByteArrayInputStream
import java.io.IOException
import java.io.InputStream
import java.util.concurrent.CancellationException

class CopiesTest {
    @get:Rule
    val folder = TemporaryFolder()
    private val directory by lazy { folder.root.resolve("received") }
    private var free = Long.MAX_VALUE
    private val copies by lazy { Copies(directory) { free } }

    private fun take(
        bytes: ByteArray,
        name: String? = "a.jpg",
    ) = copies.take(name, ByteArrayInputStream(bytes)) {}

    private fun left() = directory.list().orEmpty().toList()

    @Test
    fun `copies a photo whole, whatever its name says it is`() {
        val bytes = jpeg("x".repeat(3 * BUFFER))

        val file = (take(bytes, "../../files/session.pdf") as Taken.Copied).file

        assertEquals("session.pdf", file.name)
        assertEquals(MediaKind.PHOTO, file.kind)
        assertEquals(bytes.size.toLong(), file.size)
        assertEquals(sha256(bytes), file.sha256)
        assertArrayEquals(bytes, copies.open(file.id).use { it.readBytes() })
        assertEquals("nothing is named by the other app", listOf(file.id), left())
        assertTrue(file.id.none { it == '/' || it == '.' })
    }

    @Test
    fun `reads on when the first bytes come one by one`() {
        val bytes = jpeg("slow")
        val slow =
            object : InputStream() {
                private val source = ByteArrayInputStream(bytes)

                override fun read() = source.read()

                override fun read(
                    buffer: ByteArray,
                    offset: Int,
                    length: Int,
                ) = source.read(buffer, offset, minOf(length, 1))
            }

        val taken = copies.take(null, slow) {}

        assertEquals(sha256(bytes), (taken as Taken.Copied).file.sha256)
        assertEquals("photo", taken.file.name)
    }

    @Test
    fun `leaves nothing of what it does not take`() {
        assertEquals(Taken.Refused.NOT_MEDIA, take("%PDF-1.7 and so on".encodeToByteArray(), "photo.jpg"))
        assertEquals(Taken.Refused.UNREADABLE, take(ByteArray(0)))
        val breaks =
            object : InputStream() {
                private val source = ByteArrayInputStream(jpeg("x".repeat(2 * BUFFER)))
                private var reads = 0

                override fun read() = error("not used")

                override fun read(
                    buffer: ByteArray,
                    offset: Int,
                    length: Int,
                ) = if (reads++ == 1) throw IOException("gone") else source.read(buffer, offset, length)
            }
        assertEquals(Taken.Refused.UNREADABLE, copies.take("a.jpg", breaks) {})
        assertThrows(CancellationException::class.java) {
            copies.take("a.jpg", ByteArrayInputStream(jpeg("x"))) { throw CancellationException() }
        }
        assertEquals(emptyList<String>(), left())
    }

    @Test
    fun `does not fill the phone`() {
        var chunks = 0
        val taken =
            copies.take("a.jpg", ByteArrayInputStream(jpeg("x".repeat(5 * BUFFER)))) {
                if (++chunks == 3) free = 100L * 1024 * 1024
            }

        assertEquals(Taken.Refused.NO_SPACE, taken)
        assertEquals(emptyList<String>(), left())
    }

    @Test
    fun `shows a name another app gives without its tricks`() {
        fun shown(name: String?) = displayName(name, MediaKind.VIDEO)
        assertEquals("b.mp4", shown("/data/data/a/../b.mp4"))
        assertEquals("b.mp4", shown("C:\\Users\\b.mp4"))
        assertEquals("cod.gpj", shown("\u202Ecod\n.gpj\u0000"))
        assertEquals("Ferien am Meer 🌊.mp4", shown(" Ferien am Meer 🌊.mp4 "))
        for (nothing in listOf(null, "", " ", "..", "/", "a/")) assertEquals("video", shown(nothing))
        assertEquals(200, shown("x".repeat(5000)).length)
    }
}
