package elea.media

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.nio.ByteBuffer
import java.nio.file.Files
import kotlin.io.path.writeBytes

class VideoTagsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private fun box(
        type: String,
        vararg content: ByteArray,
    ): ByteArray {
        val size = 8 + content.sumOf { it.size }
        return numbers(size) + type.toByteArray(Charsets.ISO_8859_1) + content.fold(ByteArray(0), ByteArray::plus)
    }

    private fun numbers(vararg values: Int): ByteArray =
        ByteBuffer.allocate(values.size * 4).apply { values.forEach(::putInt) }.array()

    private fun movieHeader(created: Long) = box("mvhd", numbers(0, created.toInt(), 0, 1000, 5000))

    private fun apple(vararg values: Pair<String, String>): Array<ByteArray> {
        val keys = values.map { (name, _) -> numbers(name.length + 8) + "mdta".toByteArray() + name.toByteArray() }
        val items =
            values.mapIndexed { index, (_, value) ->
                val data = box("data", numbers(1, 0), value.toByteArray())
                numbers(data.size + 8, index + 1) + data
            }
        return arrayOf(
            box("hdlr", numbers(0, 0)),
            box("keys", numbers(0, values.size), *keys.toTypedArray()),
            box("ilst", *items.toTypedArray()),
        )
    }

    private fun read(vararg boxes: ByteArray): VideoTags? {
        val file = folder.newFile().toPath()
        file.writeBytes(boxes.fold(ByteArray(0), ByteArray::plus))
        return Files.newByteChannel(file).use(::readVideoTags)
    }

    private val start = box("ftyp", "isom".toByteArray())
    private val pictures = box("mdat", ByteArray(10_000))
    private val made = 1_720_978_926L
    private val since1904 = made + 2_082_844_800

    @Test
    fun `finds the header after the pictures`() {
        val tags = checkNotNull(read(start, pictures, box("moov", movieHeader(since1904))))
        assertEquals(made, tags.createdSeconds)
        assertEquals(false, tags.hasPosition)
        assertNull(tags.creationDate)
    }

    @Test
    fun `steps over pictures of a size in 64 bits`() {
        val large = numbers(1) + "mdat".toByteArray() + numbers(0, 116) + ByteArray(100)
        assertEquals(made, read(start, large, box("moov", movieHeader(since1904)))?.createdSeconds)
    }

    @Test
    fun `a clock that was never set is no time, one that counts from 1970 is`() {
        assertNull(checkNotNull(read(box("moov", movieHeader(0)))).createdSeconds)
        assertEquals(made, read(box("moov", movieHeader(made)))?.createdSeconds)
    }

    @Test
    fun `knows a position, but not one Android has blanked`() {
        fun position(content: ByteArray) = box("moov", movieHeader(1), box("udta", box("©xyz", content)))
        assertEquals(true, read(position(numbers(18) + "+47.5596+007.5886/".toByteArray()))?.hasPosition)
        assertEquals(false, read(position(ByteArray(22)))?.hasPosition)
    }

    @Test
    fun `reads Apple's date and position, in QuickTime and in MP4`() {
        val values =
            apple(
                "com.apple.quicktime.location.ISO6709" to "+47.5596+007.5886/",
                "com.apple.quicktime.creationdate" to "2024-07-14T19:42:06+0200",
            )
        for (meta in listOf(box("meta", *values), box("meta", numbers(0), *values))) {
            val tags = checkNotNull(read(start, box("moov", movieHeader(since1904), meta)))
            assertEquals("2024-07-14T19:42:06+0200", tags.creationDate)
            assertEquals(true, tags.hasPosition)
        }
    }

    @Test
    fun `makes nothing of what is no video or breaks off`() {
        assertNull(read("not a video at all".toByteArray()))
        assertNull(read(start, numbers(0x7fffffff) + "moov".toByteArray()))
        assertNull(checkNotNull(read(box("moov", box("mvhd", numbers(0))))).createdSeconds)
        assertNull(checkNotNull(read(box("moov", box("meta", box("keys", numbers(0, 1, 900, 0)))))).creationDate)
    }
}
