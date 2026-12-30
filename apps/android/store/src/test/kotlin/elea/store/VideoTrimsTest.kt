package elea.store

import elea.core.VideoTrim
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** The trims of videos, as the queue shows them and against what the server says meanwhile. */
class VideoTrimsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var mirror: Mirror
    private lateinit var changes: Changes

    private val part = VideoTrim(2_000, 6_000)

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        mirror = Mirror(database)
        changes = Changes(database)
        sync(page(libraries = listOf(library()), assets = listOf(video(1), asset(2))))
    }

    @After
    fun close() = database.close()

    /** A video of ten seconds, or of [whole], of which the [trim] shows. */
    private fun video(
        number: Int,
        whole: Long? = 10_000,
        shown: Long? = whole,
        trim: String? = null,
        trashedAt: String? = null,
    ) = asset(
        number,
        kind = "video",
        durationMs = shown,
        trashedAt = trashedAt,
        trim = trim,
        resources = listOf(resource(number + 0x1000, "video", mimeType = "video/mp4", durationMs = whole)),
    )

    private fun sync(
        page: String,
        number: Long = changes.beginSync(),
    ) = mirror.apply(parsed(page), number)

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun seen(number: Int): Asset = checkNotNull(database.look { readAsset(it, key(number)) })

    private fun lengthOf(number: Int) =
        database.scan { readTimeline(it, TimelineView.LIBRARY) }.let { it.durationMs(it.indexOf(key(number))) }

    private fun extent(number: Int) = database.look { readExtent(it, key(number)) }

    private fun command() = checkNotNull(changes.next()).command().toString()

    private fun sent() = checkNotNull(changes.next()).also { changes.sent(it.id) }

    private fun leftovers() =
        database.look { store ->
            listOf("change_trims", "changes").sumOf {
                store.query("SELECT count(*) FROM $it") { row -> row.getLong(0) }.single()
            }
        }

    @Test
    fun `a trim shows at once, and until the server has made the part of the whole`() {
        assertEquals(10_000, lengthOf(1))
        assertEquals(VideoExtent(), extent(1))
        assertNotNull(changes.trim(key(1), part))
        assertEquals(AssetTrim(part, EditState.PENDING, 0), seen(1).trim)
        assertEquals(10_000L, seen(1).wholeMs)
        assertEquals(4_000, lengthOf(1))
        assertEquals(VideoExtent(part, isWhole = true), extent(1))
        assertEquals(part, extent(1).left)
        assertEquals(
            """{"type":"setVideoTrim","assetId":"${id(1)}","trim":{"startMs":2000,"endMs":6000}}""",
            command(),
        )

        sent()
        sync(page(assets = listOf(video(1, shown = 4_000, trim = trim(2_000, 6_000, "pending")))))
        assertEquals(VideoExtent(part, isWhole = true), extent(1))
        assertEquals(4_000, lengthOf(1))
        assertEquals(0L, leftovers())

        sync(page(assets = listOf(video(1, shown = 4_000, trim = trim(2_000, 6_000, delayMs = 700)))))
        assertEquals(AssetTrim(part, EditState.READY, 700), seen(1).trim)
        assertEquals("the whole is known on", 10_000L, seen(1).wholeMs)
        assertEquals(VideoExtent(part, made = id(0x900)), extent(1))
        assertNull("that has nothing else", extent(1).left)
        assertEquals(2_000, extent(1).startMs)
    }

    @Test
    fun `what the server sends meanwhile does not show`() {
        changes.trim(key(1), part)
        sync(page(assets = listOf(video(1))))
        assertEquals(part, seen(1).trim?.part)
        assertEquals(4_000, lengthOf(1))
        sync(page(assets = listOf(video(1, shown = 9_000, trim = trim(0, 9_000)))))
        assertEquals("nor the part somebody else chose", part, seen(1).trim?.part)
        assertEquals(VideoExtent(part, isWhole = true), extent(1))
        assertEquals(4_000, lengthOf(1))
    }

    @Test
    fun `a second trim starts from the whole, and the whole is none`() {
        sync(page(assets = listOf(video(1, shown = 4_000, trim = trim(2_000, 6_000)))))
        changes.trim(key(1), VideoTrim(0, 8_000))
        assertEquals(8_000, lengthOf(1))
        sent()
        changes.trim(key(1), VideoTrim(0, 10_000))
        assertNull(seen(1).trim)
        assertEquals(10_000, lengthOf(1))
        assertEquals("the server still has a part", VideoExtent(isWhole = true), extent(1))
        assertEquals("""{"type":"resetVideoTrim","assetIds":["${id(1)}"]}""", command())
        sent()
        sync(page(assets = listOf(video(1))))
        assertEquals(VideoExtent(), extent(1))
        assertEquals(0L, leftovers())
    }

    @Test
    fun `a trim is taken back, also before the server heard of it`() {
        val undo = checkNotNull(changes.trim(key(1), part))
        val id = checkNotNull(changes.next()).commandId
        changes.enqueue(undo)
        assertNull(seen(1).trim)
        assertEquals(10_000, lengthOf(1))
        sent()
        assertEquals("""{"type":"undoVideoTrim","commandId":"$id"}""", command())
    }

    @Test
    fun `a trim taken back leaves what was chosen since`() {
        val undo = checkNotNull(changes.trim(key(1), part))
        changes.trim(key(1), VideoTrim(0, 3_000))
        changes.enqueue(undo)
        assertEquals(VideoTrim(0, 3_000), seen(1).trim?.part)
        assertEquals(3_000, lengthOf(1))
    }

    @Test
    fun `changes nothing where there is nothing to do`() {
        assertNull("a photo", changes.trim(key(2), part))
        assertNull("the whole of a whole", changes.trim(key(1), VideoTrim(0, 10_000)))
        assertNull(changes.trim(4711, part))
        changes.trim(key(1), part)
        assertNull("the same again", changes.trim(key(1), part))
        assertEquals(1, changes.waiting())
        sync(page(assets = listOf(video(3, trashedAt = "2024-06-01T00:00:00Z"))))
        assertNull("what is in the trash", changes.trim(key(3), part))
    }

    @Test
    fun `refuses a part the video does not have`() {
        sync(page(assets = listOf(video(3, whole = null))))
        for ((number, wrong) in listOf(1 to VideoTrim(0, 11_000), 1 to VideoTrim(5_000, 5_500), 3 to part)) {
            val refusal = assertThrows(Impossible::class.java) { changes.trim(key(number), wrong) }
            assertEquals("invalid_trim", refusal.code)
        }
        assertEquals(0, changes.waiting())
    }

    @Test
    fun `a part the server could not make is tried again`() {
        sync(page(assets = listOf(video(1, shown = 4_000, trim = trim(2_000, 6_000, "failed")))))
        assertEquals(EditState.FAILED, seen(1).trim?.state)
        assertNotNull(changes.trim(key(1), part))
        assertEquals(EditState.PENDING, seen(1).trim?.state)
    }

    @Test
    fun `what the server refuses is undone, with what takes it back`() {
        sync(page(assets = listOf(video(1, shown = 8_000, trim = trim(0, 8_000)))))
        val undo = checkNotNull(changes.trim(key(1), part))
        changes.enqueue(undo)
        val refused = changes.refused(checkNotNull(changes.next()), "invalid_trim")
        assertNull("it was taken back already", refused)
        assertEquals(VideoTrim(0, 8_000), seen(1).trim?.part)
        assertEquals(8_000, lengthOf(1))
        assertEquals(0L, leftovers())

        changes.trim(key(1), part)
        assertEquals("invalid_trim", changes.refused(checkNotNull(changes.next()), "invalid_trim")?.code)
        assertEquals(8_000, lengthOf(1))
    }

    @Test
    fun `a trimmed video asks for its own poster`() {
        fun query() = database.look { wantedOfShown(it, key(1), Rendition.THUMBNAIL) }?.query
        assertEquals(mapOf("unedited" to "true"), query())
        sync(page(assets = listOf(video(1, shown = 4_000, trim = trim(2_000, 6_000)))))
        assertEquals(emptyMap<String, String>(), query())
    }

    @Test
    fun `a store from before trims reads its videos again, one without any does not`() {
        for ((kind, cursor) in listOf("video" to null, "image" to "end")) {
            val file = folder.root.resolve("$kind.sqlite")
            Database(file, MIGRATIONS.take(26)).use { old ->
                old.write {
                    it.run(
                        """
                        INSERT INTO assets (id, library_id, contributor_id, is_video, taken_at, created_at, duration_ms,
                            display, primary_resource_id, server_library_id, server_favourite, server_archived,
                            server_trashed, generation)
                        VALUES ('a', 'l', 'u', ?, 0, 0, 5000, 'processed', 'r', 'l', 0, 0, 0, 0)
                        """,
                        kind == "video",
                    )
                    it.run("UPDATE sync_state SET cursor = 'end', complete = 1")
                }
            }
            Database(file, MIGRATIONS.take(27)).use {
                assertEquals(kind, cursor, Mirror(it).cursor())
                val lengths = it.look { all -> all.query("SELECT whole_ms FROM assets") { row -> row.getLong(0) } }
                assertEquals(listOf(5000L), lengths)
            }
        }
    }

    @Test
    fun `only the asset it is about is trimmed`() {
        sync(page(assets = listOf(video(3))))
        changes.trim(key(1), part)
        assertFalse(seen(3).trim != null)
        assertEquals(10_000, lengthOf(3))
        assertTrue(database.look { isTrimQueued(it, id(1)) })
        assertFalse(database.look { isTrimQueued(it, id(3)) })
    }
}
