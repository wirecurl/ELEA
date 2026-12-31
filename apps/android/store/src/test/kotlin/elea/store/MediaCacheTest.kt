package elea.store

import okio.Buffer
import okio.Source
import okio.Timeout
import okio.buffer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.coroutines.cancellation.CancellationException

class MediaCacheTest {
    @get:Rule
    val folder = TemporaryFolder()

    private var now = 1_700_000_000_000L

    private fun cache(limit: Long = 1000) = MediaCache(folder.root, limit) { now }

    private fun MediaCache.write(
        number: Int,
        size: Int,
        version: Int = 1,
        rendition: Rendition = Rendition.THUMBNAIL,
    ) = write(rendition, id(number), version, Buffer().write(ByteArray(size)))

    private fun MediaCache.has(
        number: Int,
        version: Int = 1,
    ) = find(Rendition.THUMBNAIL, id(number), version) != null

    @Test
    fun `a map tile grows old from when it came, also in use, and leaves with the rest`() {
        val cache = cache()
        val tile = Tile(3, 4, 5)
        val look = TileLook(dark = true, german = false)
        assertNull(cache.find(tile, look))
        cache.write(tile, look, Buffer().writeUtf8("map"))
        assertEquals("map", cache.find(tile, look)?.readText())
        assertNull(cache.find(Tile(3, 5, 4), look))
        assertNull(cache.find(tile, look.copy(dark = false)))
        assertNull(cache.find(tile, look.copy(german = true)))
        assertFalse(cache.isOld(tile, look))

        now += TimeUnit.HOURS.toMillis(25)
        assertNotNull(cache.find(tile, look))
        assertTrue(cache.isOld(tile, look))

        cache.write(1, 990)
        cache.write(2, 9)
        assertNull(cache.find(tile, look))
    }

    @Test
    fun `keeps each rendition and version apart`() {
        val cache = cache()
        cache.write(1, size = 5)
        assertEquals(5L, cache.find(Rendition.THUMBNAIL, id(1), 1)?.length())
        assertNull(cache.find(Rendition.THUMBNAIL, id(1), 2))
        assertNull(cache.find(Rendition.PREVIEW, id(1), 1))
        cache.write(1, size = 7, version = 2)
        assertEquals(7L, cache.find(Rendition.THUMBNAIL, id(1), 2)?.length())
    }

    @Test
    fun `what an album shows is apart from the libraries, and goes in every rendition`() {
        val cache = cache()
        val renditions = listOf(Rendition.THUMBNAIL, Rendition.PREVIEW)
        for (rendition in renditions) {
            cache.writeShared(rendition, id(1), 1, Buffer().writeUtf8("goes"))
            cache.writeShared(rendition, id(2), 1, Buffer().writeUtf8("stays"))
        }
        cache.write(1, 5)
        assertNull(cache.find(Rendition.PREVIEW, id(1), 1))

        cache.keep(Pictured.SHARED) { it == id(2) }

        for (rendition in renditions) {
            assertNull(cache.findShared(rendition, id(1), 1))
            assertEquals("stays", cache.findShared(rendition, id(2), 1)?.readText())
        }
        assertTrue("the user's own", cache.has(1))
    }

    @Test
    fun `light counts only with what tells how the picture comes from it, and goes with its file`() {
        val cache = cache()
        cache.writeRendering(id(1), 1, "old")
        cache.writeLight(id(1), 1, Buffer().writeUtf8("light"))
        assertNull("the old one is not of this light", cache.findLight(id(1), 1))
        cache.writeRendering(id(1), 1, "new")
        assertEquals("light" to "new", cache.findLight(id(1), 1)?.run { picture.readText() to rendering })
        assertNull(cache.findLight(id(1), 2))

        cache.keep(Pictured.OWN) { it == id(1) }
        assertNotNull(cache.findLight(id(1), 1))
        cache.keep(Pictured.OWN) { it == id(2) }
        assertNull(cache.findLight(id(1), 1))
        assertEquals("nothing is left", 0, folder.root.walk().count { it.isFile })
    }

    @Test
    fun `what an earlier process began to write goes, but nothing that is being written`() {
        val cache = cache()
        cache.write(1, 5)
        val directory = checkNotNull(checkNotNull(cache.find(Rendition.THUMBNAIL, id(1), 1)).parentFile)
        val left = directory.resolve("partial1.tmp").apply { writeText("half of a picture") }
        var goesOn = false
        val slow =
            object : Source by Buffer().writeUtf8("whole") {
                override fun read(
                    sink: Buffer,
                    byteCount: Long,
                ): Long {
                    if (goesOn) return -1
                    cache.keep(Pictured.OWN) { it == id(1) }
                    goesOn = true
                    sink.writeUtf8("whole")
                    return 5
                }
            }

        cache.write(Rendition.THUMBNAIL, id(2), 1, slow.buffer())

        assertFalse(left.exists())
        assertTrue(cache.has(1))
        assertEquals("whole", cache.find(Rendition.THUMBNAIL, id(2), 1)?.readText())
    }

    @Test
    fun `makes room by deleting what was not used for longest`() {
        val cache = cache()
        cache.write(1, 400)
        now += TimeUnit.DAYS.toMillis(2)
        cache.write(2, 400)
        now += TimeUnit.DAYS.toMillis(2)
        assertTrue("used again", cache.has(1))

        cache.write(3, 400)

        assertEquals(listOf(true, false, true), listOf(1, 2, 3).map { cache.has(it) })
    }

    @Test
    fun `counts what an earlier process left`() {
        cache().write(1, 900)
        now += TimeUnit.DAYS.toMillis(2)
        val cache = cache()
        cache.write(2, 200)
        assertEquals(listOf(false, true), listOf(1, 2).map { cache.has(it) })
    }

    @Test
    fun `writing the same file twice keeps one`() {
        val cache = cache()
        repeat(2) { cache.write(1, 600) }
        assertTrue(cache.has(1))
    }

    @Test
    fun `a download that breaks off leaves nothing`() {
        val cache = cache()
        val broken =
            object : Source {
                override fun read(
                    sink: Buffer,
                    byteCount: Long,
                ): Long = throw IOException("gone")

                override fun timeout() = Timeout.NONE

                override fun close() = Unit
            }
        assertThrows(IOException::class.java) { cache.write(Rendition.THUMBNAIL, id(1), 1, broken.buffer()) }
        assertNull(cache.find(Rendition.THUMBNAIL, id(1), 1))
        assertEquals(0, folder.root.walk().count { it.isFile })
    }

    @Test
    fun `spares a file that is being written, but not one given up long ago`() {
        val cache = cache()
        cache.write(1, 1)
        val directory = checkNotNull(checkNotNull(cache.find(Rendition.THUMBNAIL, id(1), 1)).parentFile)
        val partial = directory.resolve("partial1.tmp").apply { writeBytes(ByteArray(600)) }
        partial.setLastModified(now)
        cache.write(2, 600)
        assertTrue(partial.exists())

        now += TimeUnit.DAYS.toMillis(2)
        cache.write(3, 600)
        assertTrue(!partial.exists())
        assertNotNull(cache.find(Rendition.THUMBNAIL, id(3), 1))
    }

    @Test
    fun `an id that is none names no file`() {
        listOf("../../elsewhere", "", "x/../y").forEach { id ->
            assertThrows(id, IllegalArgumentException::class.java) { cache().find(Rendition.THUMBNAIL, id, 1) }
        }
    }

    @Test
    fun `keeps nothing that arrives after it was closed`() {
        val cache = cache()
        cache.write(1, 5)
        cache.close()
        assertThrows(CancellationException::class.java) { cache.write(2, 5) }
        assertEquals(1, folder.root.walk().count { it.isFile })
    }
}
