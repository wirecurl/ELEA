package elea.store

import kotlinx.serialization.SerializationException
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class MirrorTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var mirror: Mirror

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        mirror = Mirror(database)
    }

    @After
    fun close() = database.close()

    private fun apply(page: String) = mirror.apply(parsed(page), sync = 1)

    private fun rows(sql: String) = database.look { it.query(sql) { row -> row.textOrNull(0) } }

    private fun assets() = rows("SELECT id FROM assets ORDER BY id")

    private fun entries() = rows("SELECT album_id || '/' || asset_id FROM album_assets ORDER BY 1")

    @Test
    fun `a row replaces what the store has under its id and keeps its key`() {
        apply(page(assets = listOf(asset(1), asset(2)), cursor = "1"))
        val key = rows("SELECT key FROM assets WHERE id = '${id(1)}'")

        apply(page(assets = listOf(asset(1, favourite = true, taken = null)), cursor = "2"))

        assertEquals(key, rows("SELECT key FROM assets WHERE id = '${id(1)}'"))
        assertEquals(listOf("1"), rows("SELECT favourite FROM assets WHERE id = '${id(1)}'"))
        assertEquals(listOf(null), rows("SELECT capture_source FROM assets WHERE id = '${id(1)}'"))
        assertEquals("one file per asset", listOf("2"), rows("SELECT count(*) FROM resources"))
        assertEquals("2", mirror.cursor())
    }

    @Test
    fun `knows photos with motion by what the server says, or an older one by their files`() {
        val pair = listOf(resource(21), resource(22, role = "pairedVideo"))
        val clip = listOf(resource(31, role = "video"), resource(32, role = "pairedVideo"))
        apply(
            page(
                assets =
                    listOf(
                        asset(1, live = true),
                        asset(2, resources = pair),
                        asset(3, kind = "video", resources = clip),
                        asset(4, live = false, resources = listOf(resource(41), resource(42, role = "pairedVideo"))),
                        asset(5),
                    ),
            ),
        )
        val live = "SELECT id FROM assets WHERE live = 1 ORDER BY id"
        assertEquals(listOf(id(1), id(2)), rows(live))

        apply(page(assets = listOf(asset(1, live = false), asset(5, live = true))))
        assertEquals("an edit may lose its motion", listOf(id(2), id(5)), rows(live))
    }

    @Test
    fun `knows which photos have a RAW`() {
        val raw = resource(9, "alternatePhoto", raw = true)
        val base = resource(12, "adjustmentBasePhoto", raw = true)
        apply(
            page(
                assets =
                    listOf(
                        asset(1, resources = listOf(resource(8), raw)),
                        asset(2, resources = listOf(resource(10, raw = true))),
                        asset(3, resources = listOf(resource(11), base)),
                    ),
            ),
        )
        val timeline = database.scan { readTimeline(it, TimelineView.LIBRARY) }
        assertEquals(listOf(false, true, true), (0..2).map(timeline::isRaw))
    }

    @Test
    fun `is complete after the last page, not before`() {
        assertNull(mirror.cursor())
        apply(page(cursor = "1", hasMore = true))
        assertFalse(mirror.isComplete())
        apply(page(cursor = "2"))
        assertTrue(mirror.isComplete())
    }

    @Test
    fun `tells whether anything shown may have changed`() {
        assertTrue(apply(page(assets = listOf(asset(1)))))
        assertFalse(apply(page(cursor = "7")))
        assertEquals("7", mirror.cursor())
        assertTrue(apply(page(tombstones = listOf(gone("asset", id(1))))))
        mirror.beginResync()
        assertTrue(apply(page(libraries = emptyList())))
        assertFalse(apply(page()))
    }

    @Test
    fun `tombstones go before rows, so an asset that came back stays`() {
        apply(page(assets = listOf(asset(1))))
        apply(page(assets = listOf(asset(1)), tombstones = listOf(gone("asset", id(1)))))
        assertEquals(listOf(id(1)), assets())
    }

    @Test
    fun `a library that is gone takes its assets, stacks and album entries with it`() {
        apply(
            page(
                libraries = listOf(library(), library(SHARED, "shared", listOf(user(), user(id(9), "Bo")))),
                assets = listOf(asset(1), asset(2, library = SHARED)),
                albums = listOf(album(5)),
                albumAssets = listOf(entry(5, 1), entry(5, 2)),
            ),
        )
        assertEquals(listOf("3"), rows("SELECT count(*) FROM library_members"))

        apply(page(tombstones = listOf(gone("library", SHARED))))

        assertEquals(listOf(id(1)), assets())
        assertEquals(listOf("${id(5)}/${id(1)}"), entries())
        assertEquals(listOf(PERSONAL), rows("SELECT id FROM libraries"))
        assertEquals(listOf("1"), rows("SELECT count(*) FROM library_members"))
        assertEquals(listOf("1"), rows("SELECT count(*) FROM resources"))
    }

    @Test
    fun `every kind of tombstone removes what it names`() {
        apply(
            page(
                assets = listOf(asset(1, stack = 7), asset(2, stack = 7)),
                stacks = listOf(stack(7, keyAsset = 1)),
                albums = listOf(album(5), album(6)),
                albumAssets = listOf(entry(5, 1), entry(5, 2), entry(6, 1), entry(6, 2)),
            ),
        )

        apply(page(tombstones = listOf(goneEntry(5, 1))))
        assertEquals(listOf("${id(5)}/${id(2)}", "${id(6)}/${id(1)}", "${id(6)}/${id(2)}"), entries())
        apply(page(tombstones = listOf(gone("album", id(6)))))
        assertEquals(listOf("${id(5)}/${id(2)}"), entries())
        apply(page(tombstones = listOf(gone("stack", id(7)))))
        assertEquals(listOf(null, null), rows("SELECT stack_id FROM assets"))
        apply(page(tombstones = listOf(gone("asset", id(2)))))
        assertEquals(emptyList<String>(), entries())
        assertEquals(listOf(id(1)), assets())
    }

    @Test
    fun `what the store does not know is skipped and the rest of the page applies`() {
        apply(page(assets = listOf(asset(1), asset(2)), albums = listOf(album(5)), albumAssets = listOf(entry(5, 1))))

        apply(
            page(
                assets = listOf(asset(3)),
                people = listOf(person(20, cover = 30)),
                faces = listOf(face(30, asset = 1, person = 20)),
                tombstones =
                    listOf(
                        gone("person", id(1)),
                        gone("face", id(1)),
                        gone("libraryFaces", PERSONAL),
                        gone("something newer", id(1)),
                        """{"kind":"something without an id","count":3}""",
                        gone("asset", id(2)),
                    ),
                cursor = "42",
            ),
        )

        assertEquals(listOf(id(1), id(3)), assets())
        assertEquals(listOf("${id(5)}/${id(1)}"), entries())
        assertEquals("the next sync goes on", "42", mirror.cursor())

        assertFalse("people alone change nothing shown", apply(page(people = listOf(person(21, cover = 31)))))
    }

    @Test
    fun `an album entry may come before its asset`() {
        apply(page(albums = listOf(album(5)), albumAssets = listOf(entry(5, 1)), cursor = "1", hasMore = true))
        apply(page(assets = listOf(asset(1))))
        assertEquals(listOf("${id(5)}/${id(1)}"), entries())
    }

    @Test
    fun `a file that moved to another asset follows it, whichever comes first`() {
        apply(page(assets = listOf(asset(1), asset(2))))
        val file = id(0x1001)

        apply(page(assets = listOf(asset(2).replace(id(0x1002), file), asset(1).replace(file, id(0x1003)))))

        assertEquals(
            listOf(id(2)),
            rows("SELECT a.id FROM resources r JOIN assets a ON a.key = r.asset_key WHERE r.id = '$file'"),
        )
    }

    @Test
    fun `a resync empties nothing before its last page and then removes what it did not bring`() {
        apply(
            page(
                users = listOf(user(), user(id(9), "Bo")),
                libraries = listOf(library(), library(SHARED, "shared")),
                stacks = listOf(stack(7, 1), stack(8, 2)),
                assets = listOf(asset(1), asset(2), asset(3)),
                albums = listOf(album(5), album(6)),
                albumAssets = listOf(entry(5, 1), entry(5, 2), entry(6, 1)),
            ),
        )

        mirror.beginResync()
        assertNull(mirror.cursor())
        apply(page(assets = listOf(asset(1)), users = listOf(user()), cursor = "1", hasMore = true))
        assertEquals(listOf(id(1), id(2), id(3)), assets())
        apply(
            page(
                libraries = listOf(library()),
                stacks = listOf(stack(7, 1)),
                assets = listOf(asset(3)),
                albums = listOf(album(5)),
                albumAssets = listOf(entry(5, 1)),
                cursor = "2",
            ),
        )

        assertEquals(listOf(id(1), id(3)), assets())
        assertEquals(listOf(ME), rows("SELECT id FROM users"))
        assertEquals(listOf(PERSONAL), rows("SELECT id FROM libraries"))
        assertEquals(listOf(id(7)), rows("SELECT id FROM stacks"))
        assertEquals(listOf(id(5)), rows("SELECT id FROM albums"))
        assertEquals(listOf("${id(5)}/${id(1)}"), entries())
        assertEquals("2", mirror.cursor())
    }

    @Test
    fun `after a resync, a sync removes nothing on its own`() {
        apply(page(assets = listOf(asset(1))))
        mirror.beginResync()
        apply(page(assets = listOf(asset(1), asset(2))))
        apply(page(assets = listOf(asset(3))))
        assertEquals(listOf(id(1), id(2), id(3)), assets())
    }

    @Test
    fun `a resync that is told to start over again still removes what is gone`() {
        apply(page(assets = listOf(asset(1), asset(2))))
        mirror.beginResync()
        apply(page(assets = listOf(asset(1)), cursor = "1", hasMore = true))
        mirror.beginResync()
        apply(page(assets = listOf(asset(2))))
        assertEquals(listOf(id(2)), assets())
    }

    @Test
    fun `a page that cannot be read is an error of the answer`() {
        listOf(
            asset(1, taken = "yesterday"),
            asset(1, createdAt = "2024-13-01T00:00:00Z"),
            asset(1, thumbhash = "not base64!"),
            asset(1, sha256 = "xyz"),
        ).forEach { broken ->
            assertThrows(broken, SerializationException::class.java) { parsed(page(assets = listOf(broken))) }
        }
    }
}
