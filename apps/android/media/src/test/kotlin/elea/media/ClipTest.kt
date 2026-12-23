package elea.media

import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.file.Files
import kotlin.io.path.writeBytes

/** The cases of `crates/media/src/motion.rs`, which has to find the same clips. */
class ClipTest {
    @get:Rule
    val folder = TemporaryFolder()

    private fun find(
        photo: ByteArray,
        xmp: String? = null,
    ): Clip? {
        val file = folder.newFile().toPath()
        file.writeBytes(photo)
        return Files.newByteChannel(file).use { findClip(it, xmp) }
    }

    private fun microVideo(distance: Any) =
        """<rdf:Description GCamera:MicroVideo="1" GCamera:MicroVideoOffset="$distance"/>"""

    private fun container(
        vararg items: Pair<String, Any?>,
        motionPhoto: String = "1",
    ) = """
        <rdf:Description xmlns:Camera="http://ns.google.com/photos/1.0/camera/" Camera:MotionPhoto="$motionPhoto"
            Camera:MotionPhotoVersion="1" Camera:MotionPhotoPresentationTimestampUs="0"><Container:Directory><rdf:Seq>
        ${items.joinToString("") { (semantic, length) ->
        val size = length?.let { """Item:Length="$it"""" }.orEmpty()
        """<rdf:li rdf:parseType="Resource"><Container:Item Item:Mime="x/y" $size Item:Semantic="$semantic"/></rdf:li>"""
    }}
        </rdf:Seq></Container:Directory></rdf:Description>
        """

    private fun numbers(
        vararg values: Int,
        order: ByteOrder = ByteOrder.BIG_ENDIAN,
    ): ByteArray =
        ByteBuffer
            .allocate(values.size * 4)
            .order(order)
            .apply { values.forEach(::putInt) }
            .array()

    private fun little(vararg values: Int) = numbers(*values, order = ByteOrder.LITTLE_ENDIAN)

    private fun box(
        type: String,
        content: ByteArray = ByteArray(0),
    ) = numbers(content.size + 8) + type.toByteArray() + content

    private val still = byteArrayOf(-1, -40) + " a photo ".toByteArray() + byteArrayOf(-1, -39)
    private val start = box("ftyp", "isom".toByteArray() + numbers(512)) + box("moov", "index".toByteArray())
    private val video = start + box("free") + box("mdat", ByteArray(100) { 7 })
    private val image =
        box("ftyp", "heic".toByteArray() + numbers(0)) + box("meta", "items".toByteArray()) +
            box("mdat", "hevc".toByteArray())

    /** Samsung's trailer with a clip and a second block. */
    private fun trailer(video: ByteArray): ByteArray {
        val name = "MotionPhoto_Data".toByteArray()
        val clip = numbers(0x300a) + little(name.size) + name + video
        val time = numbers(0x010a) + little(14) + "Image_UTC_Data17".toByteArray()
        val directory =
            "SEFH".toByteArray() + little(107, 2) +
                numbers(0x300a) + little(clip.size + time.size, clip.size) +
                numbers(0x010a) + little(time.size, time.size)
        return clip + time + directory + little(directory.size) + "SEFT".toByteArray()
    }

    private fun clipAt(offset: Int) = Clip(offset.toLong(), video.size.toLong())

    @Test
    fun `finds a clip where the metadata says, by either format`() {
        val photo = still + video
        assertEquals(clipAt(still.size), find(photo, microVideo(video.size)))
        assertEquals(clipAt(still.size), find(photo, container("Primary" to null, "MotionPhoto" to video.size)))
        assertEquals(clipAt(still.size), find(photo, container("Primary" to 0, "MotionPhoto" to video.size)))
        val elements =
            """
            <GCamera:MotionPhoto>1</GCamera:MotionPhoto><rdf:li><Item:Length>${video.size}</Item:Length>
            <Item:Semantic>MotionPhoto</Item:Semantic></rdf:li>
            """
        assertEquals(clipAt(still.size), find(photo, elements))
    }

    @Test
    fun `counts what lies around the clip`() {
        val padded = still + ByteArray(24) + video
        assertEquals(clipAt(still.size + 24), find(padded, microVideo(video.size)))
        val more = container("Primary" to 0, "GainMap" to 5, "MotionPhoto" to video.size, "Later" to 3)
        assertEquals(clipAt(still.size + 5), find(still + ByteArray(5) + video + ByteArray(3), more))
        assertEquals("finds nothing without all lengths", null, find(still + video, container("MotionPhoto" to null)))
    }

    @Test
    fun `asks the second hint when the first one lies`() {
        val xmp = container("MotionPhoto" to 3) + microVideo(video.size)
        assertEquals(clipAt(still.size), find(still + video, xmp))
    }

    @Test
    fun `finds nothing where the metadata lies`() {
        val photo = still + video
        val wrong =
            listOf(
                0,
                1,
                video.size - 1,
                video.size + 1,
                photo.size,
                photo.size + 1,
                Long.MAX_VALUE,
                -5,
                "x",
                "9".repeat(30),
            )
        for (distance in wrong) {
            assertEquals("$distance", null, find(photo, microVideo(distance)))
            assertEquals("$distance", null, find(photo, container("MotionPhoto" to distance)))
        }
        assertEquals(null, find(photo, container("MotionPhoto" to Long.MAX_VALUE, "Later" to Long.MAX_VALUE)))
        assertEquals("a video is no photo", null, find(video, microVideo(video.size)))
        assertEquals("an ordinary photo", null, find(photo))
        assertEquals("one that names no video", null, find(photo, container("Primary" to 0, "GainMap" to video.size)))
        assertEquals(null, find(ByteArray(0), microVideo(1)))
    }

    @Test
    fun `leaves alone what the camera marked as still`() {
        assertEquals(null, find(still + video, container("MotionPhoto" to video.size, motionPhoto = "0")))
        assertEquals(null, find(still + trailer(video), container(motionPhoto = "-1")))
    }

    @Test
    fun `an incomplete clip does not count`() {
        for (length in 0..<video.size) {
            val photo = still + video.copyOf(length)
            assertEquals("cut to $length bytes", null, find(photo, microVideo(length)))
        }
        val noMedia = still + start
        assertEquals(null, find(noMedia, microVideo(start.size)))
    }

    @Test
    fun `boxes may have long sizes or run to the end`() {
        fun media(size: Long) =
            start + numbers(1) + "mdat".toByteArray() + ByteBuffer.allocate(8).putLong(size).array() + ByteArray(10)
        val long = media(26)
        assertEquals(Clip(still.size.toLong(), long.size.toLong()), find(still + long, microVideo(long.size)))
        val open = start + numbers(0) + "mdat".toByteArray() + ByteArray(10)
        assertEquals(Clip(still.size.toLong(), open.size.toLong()), find(still + open, microVideo(open.size)))
        for (size in listOf(0, 15, 27, -1, Long.MAX_VALUE)) {
            assertEquals("$size", null, find(still + media(size), microVideo(long.size)))
        }
    }

    @Test
    fun `gives up on endless boxes`() {
        val endless = (1..5000).fold(video) { all, _ -> all + box("free") }
        assertEquals(null, find(still + endless, microVideo(endless.size)))
    }

    @Test
    fun `follows Samsung's trailer, also with sound behind it`() {
        val trailer = trailer(video)
        val photo = still + trailer
        val found = clipAt(still.size + 24)
        assertEquals(found, find(photo))
        val sound = photo + "QDIO".toByteArray() + ByteArray(16) + little(20) + "QDIOBS".toByteArray()
        assertEquals(found, find(sound))
        // The XMP counts from the clip to the end of the file, trailer included.
        val cut = photo.copyOf(photo.size - 1) + 'X'.code.toByte()
        assertEquals("ends where the trailer begins", found, find(cut, microVideo(trailer.size - 24)))
    }

    @Test
    fun `finds nothing by a broken trailer`() {
        val photo = still + trailer(video)
        val directory = photo.size - 8 - 36
        val broken =
            listOf(
                photo.size - 8 to -1,
                photo.size - 8 to 0,
                photo.size - 8 to 0xffff,
                directory to 0,
                directory + 8 to 0,
                directory + 16 to -1,
                directory + 16 to 0,
                directory + 20 to -1,
                directory + 20 to 0,
                still.size + 4 to -1,
            )
        for ((at, value) in broken) {
            val bytes = photo.copyOf()
            little(value).copyInto(bytes, at)
            assertEquals("$value at $at", null, find(bytes))
        }
        assertEquals(null, find(photo.copyOfRange(photo.size - 8, photo.size)))
        assertEquals(null, find("QDIOBS".toByteArray()))
        assertEquals(null, find(numbers(-1) + "QDIOBS".toByteArray()))
    }

    @Test
    fun `a HEIC keeps its clip in a box`() {
        val google = image + box("mpvd", video)
        val offset = image.size + 8
        assertEquals(clipAt(offset), find(google))
        assertEquals("cut short", null, find(google.copyOf(google.size - 1)))
        assertEquals(null, find(image + box("mpvd")))
        assertEquals(null, find(image))

        fun pointer(
            offset: Int,
            size: Int,
        ) = box("sefd", trailer("mpv2".toByteArray() + numbers(offset, size)))
        assertEquals(clipAt(offset), find(google + pointer(offset, video.size)))
        // The trailer alone also leads there.
        val unnamed = image + box("free", video)
        assertEquals(clipAt(offset), find(unnamed + pointer(offset, video.size)))
        assertEquals(null, find(unnamed + pointer(offset + 1, video.size)))
        assertEquals(null, find(unnamed + pointer(offset, video.size * 9)))
        assertEquals(null, find(unnamed + pointer(-1, -1)))
    }

    @Test
    fun `reads a huge XMP in time`() {
        val huge = container("MotionPhoto" to video.size) + "<rdf:li Item:X=\"${"a:b ".repeat(500_000)}".repeat(4)
        assertEquals(clipAt(still.size), find(still + video, huge))
    }
}
