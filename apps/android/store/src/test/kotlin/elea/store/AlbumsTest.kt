package elea.store

import kotlinx.serialization.json.jsonPrimitive
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.util.UUID

/** Albums as the server said them, with the queued changes on top. */
class AlbumsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var mirror: Mirror
    private lateinit var changes: Changes

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        mirror = Mirror(database)
        changes = Changes(database)
    }

    @After
    fun close() = database.close()

    private fun sync(page: String) = mirror.apply(parsed(page), changes.beginSync())

    /** Three photos, of which the first two are in album 9. */
    private fun trip() =
        sync(
            page(
                assets = listOf(asset(1), asset(2), asset(3)),
                albums = listOf(album(9)),
                albumAssets = listOf(entry(9, 1), entry(9, 2)),
            ),
        )

    private fun keys(vararg numbers: Int) =
        numbers
            .map { number ->
                database
                    .look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }
                    .single()
            }.toLongArray()

    private fun change(vararg albumChanges: AlbumChange) = changes.enqueue(albumChanges.toList())

    private fun albums() = database.look(::readAlbums)

    /** The names of the albums with how many photos are in each. */
    private fun shown() = albums().map { it.name to it.count }

    /** The photos in an album by number. */
    private fun within(album: String) =
        database.look { connection ->
            val sql = "SELECT id FROM assets WHERE trashed = 0 AND id IN (${entryIds("?1")}) ORDER BY id"
            connection.query(sql, album) { it.getText(0).takeLast(4).toInt(16) }
        }

    private fun next() = checkNotNull(changes.next())

    private fun sendAll() = generateSequence { changes.next() }.onEach { changes.sent(it.id) }.toList()

    /** The commands that wait, as the server gets them, and as if it had taken them. */
    private fun commands() = sendAll().map { it.command() }

    @Test
    fun `lists the newest first, each with the photo added last`() {
        sync(
            page(
                assets = listOf(asset(1), asset(2, thumbhash = "AQID"), asset(3), asset(4)),
                albums =
                    listOf(
                        album(7, "Old", "2024-01-01T00:00:00Z"),
                        album(8, "Same time"),
                        album(9, "Empty"),
                    ),
                albumAssets =
                    listOf(
                        entry(7, 1, "2024-06-03T00:00:00Z"),
                        entry(7, 2, "2024-06-04T00:00:00Z"),
                        entry(7, 3, "2024-06-02T00:00:00Z"),
                        entry(8, 3),
                        entry(8, 4),
                    ),
            ),
        )
        assertEquals(listOf("Empty" to 0, "Same time" to 2, "Old" to 3), shown())
        val (empty, same, old) = albums()
        assertNull(empty.cover)
        assertEquals("of two added at once the later id", keys(4).single(), same.cover?.key)
        assertEquals(Cover(keys(2).single(), byteArrayOf(1, 2, 3)), old.cover)
    }

    @Test
    fun `counts archived photos but none in the trash or not in the store`() {
        sync(
            page(
                assets = listOf(asset(1, archived = true), asset(2, trashedAt = "2024-06-02T00:00:00Z")),
                albums = listOf(album(9)),
                albumAssets = listOf(entry(9, 1), entry(9, 2, "2024-07-01T00:00:00Z"), entry(9, 3)),
            ),
        )
        assertEquals(listOf("Trip" to 1), shown())
        assertEquals(keys(1).single(), albums().single().cover?.key)
    }

    @Test
    fun `an album made offline can be filled, renamed and deleted before the server knows it`() {
        trip()
        val made = AlbumChange.Create("Summer")
        change(made, AlbumChange.Add(made.album, keys(2, 3)))
        assertEquals(7, UUID.fromString(made.album).version())
        assertEquals(listOf("Summer" to 2, "Trip" to 2), shown())
        assertEquals(listOf(2, 3), within(made.album))

        change(AlbumChange.Rename(made.album, "Lisbon"))
        change(AlbumChange.Remove(made.album, keys(2)))
        assertEquals(listOf("Lisbon" to 1, "Trip" to 2), shown())

        change(AlbumChange.Delete(made.album))
        assertEquals(listOf("Trip" to 2), shown())

        val sent = commands()
        assertEquals(
            listOf("createAlbum", "addToAlbum", "renameAlbum", "removeFromAlbum", "deleteAlbum"),
            sent.map { it.getValue("type").jsonPrimitive.content },
        )
        assertEquals(setOf(made.album), sent.map { it.getValue("albumId").jsonPrimitive.content }.toSet())
        assertEquals(
            """{"type":"createAlbum","albumId":"${made.album}","name":"Summer"}""",
            sent.first().toString(),
        )
        assertEquals(
            """{"type":"addToAlbum","albumId":"${made.album}","assetIds":["${id(2)}","${id(3)}"]}""",
            sent[1].toString(),
        )
    }

    @Test
    fun `what the server has in an album can be taken out and put back`() {
        trip()
        change(AlbumChange.Remove(id(9), keys(1, 2)))
        assertEquals(listOf("Trip" to 0), shown())
        assertNull(albums().single().cover)
        change(AlbumChange.Add(id(9), keys(1)))
        assertEquals(listOf(1), within(id(9)))
        change(AlbumChange.Delete(id(9)))
        assertEquals(emptyList<Any>(), shown())
    }

    @Test
    fun `a photo added on the phone becomes the cover`() {
        trip()
        change(AlbumChange.Add(id(9), keys(3)))
        assertEquals(keys(3).single(), albums().single().cover?.key)
    }

    @Test
    fun `the user chooses the cover, and leaves it to the server again`() {
        trip()
        val (first, second) = keys(1, 2).toList()
        change(AlbumChange.Cover(id(9), first))
        assertEquals(first to true, albums().single().let { it.cover?.key to it.isCoverChosen })
        change(AlbumChange.Add(id(9), keys(3)))
        assertEquals("what is added stays behind it", first, albums().single().cover?.key)
        assertFalse("it is already", change(AlbumChange.Cover(id(9), first)))

        change(AlbumChange.Cover(id(9), null))
        assertEquals(keys(3).single() to false, albums().single().let { it.cover?.key to it.isCoverChosen })
        assertFalse("nobody chose one", change(AlbumChange.Cover(id(9), null)))
        assertFalse("not in the album", change(AlbumChange.Cover(id(9), 4711)))
        assertFalse("no such album", change(AlbumChange.Cover(id(8), second)))

        assertEquals(
            listOf(
                """{"type":"setAlbumCover","albumId":"${id(9)}","assetId":"${id(1)}"}""",
                """{"type":"addToAlbum","albumId":"${id(9)}","assetIds":["${id(3)}"]}""",
                """{"type":"setAlbumCover","albumId":"${id(9)}"}""",
            ),
            commands().map { it.toString() },
        )
    }

    @Test
    fun `a chosen cover that leaves the album stands for it no more, until it is back`() {
        trip()
        change(AlbumChange.Cover(id(9), keys(1).single()))

        fun shown() = albums().single().let { it.cover?.key to it.isCoverChosen }
        change(AlbumChange.Remove(id(9), keys(1)))
        assertEquals(keys(2).single() to false, shown())
        assertFalse("nor can it be chosen", change(AlbumChange.Cover(id(9), keys(1).single())))
        change(AlbumChange.Add(id(9), keys(1)))
        assertEquals(keys(1).single() to true, shown())
        changes.enqueue(Change.TRASH, keys(1))
        assertEquals(keys(2).single() to false, shown())
    }

    @Test
    fun `a cover the server refuses is the one before again`() {
        trip()
        change(AlbumChange.Cover(id(9), keys(1).single()), AlbumChange.Rename(id(9), "Lisbon"))
        assertEquals("asset_not_in_album", changes.refused(next(), "asset_not_in_album")?.code)
        val album = albums().single()
        assertEquals(
            Triple(keys(2).single(), false, "Lisbon"),
            Triple(album.cover?.key, album.isCoverChosen, album.name),
        )
    }

    @Test
    fun `an album is shown in the order chosen for it here, of which the server hears nothing`() {
        sync(
            page(
                assets =
                    listOf(
                        asset(1, "2024-05-02T12:00:00"),
                        asset(2, "2024-04-01T12:00:00"),
                        asset(3, "2024-05-01T12:00:00"),
                        asset(4),
                    ),
                albums = listOf(album(8), album(9)),
                albumAssets =
                    listOf(
                        entry(9, 1, "2024-06-02T00:00:00Z"),
                        entry(9, 2, "2024-06-03T00:00:00Z"),
                        entry(9, 3, "2024-06-01T00:00:00Z"),
                    ),
            ),
        )

        fun orders() = albums().associate { it.id to it.order }

        fun shown(order: AlbumOrder): List<Long> {
            val timeline = database.scan { readTimeline(it, TimelineView.Album(id(9), order)) }
            assertEquals(order == AlbumOrder.ADDED, timeline.isRanked)
            assertEquals(if (order == AlbumOrder.ADDED) 0 else 2, timeline.months.size)
            return (0 until timeline.size).map(timeline::key)
        }
        assertEquals(mapOf(id(8) to AlbumOrder.OLDEST, id(9) to AlbumOrder.OLDEST), orders())
        changes.setOrder(id(9), AlbumOrder.ADDED)
        changes.setOrder(id(9), AlbumOrder.NEWEST)
        assertEquals(mapOf(id(8) to AlbumOrder.OLDEST, id(9) to AlbumOrder.NEWEST), orders())
        assertNull(changes.next())

        assertEquals(keys(2, 3, 1).toList(), shown(AlbumOrder.OLDEST))
        assertEquals(keys(1, 3, 2).toList(), shown(AlbumOrder.NEWEST))
        assertEquals(keys(2, 1, 3).toList(), shown(AlbumOrder.ADDED))
        change(AlbumChange.Add(id(9), keys(4)))
        assertEquals("on its way", keys(4, 2, 1, 3).toList(), shown(AlbumOrder.ADDED))
        change(AlbumChange.Remove(id(9), keys(2)))
        assertEquals(keys(4, 1, 3).toList(), shown(AlbumOrder.ADDED))
    }

    @Test
    fun `leaves out what changes nothing`() {
        trip()
        sync(page(assets = listOf(asset(4, trashedAt = "2024-06-02T00:00:00Z"))))
        assertFalse("in it already", change(AlbumChange.Add(id(9), keys(1, 2))))
        assertFalse("not in it", change(AlbumChange.Remove(id(9), keys(3))))
        assertFalse("in the trash", change(AlbumChange.Add(id(9), keys(4))))
        assertFalse("the same name", change(AlbumChange.Rename(id(9), "Trip")))
        assertFalse("no such photo", change(AlbumChange.Add(id(9), longArrayOf(4711))))
        assertFalse(change())
        change(AlbumChange.Delete(id(9)))
        sendAll()
        assertFalse("the album is gone", change(AlbumChange.Rename(id(9), "Late"), AlbumChange.Add(id(9), keys(3))))
        assertFalse(change(AlbumChange.Delete(id(9))))
        assertNull(changes.next())
    }

    @Test
    fun `a photo is added once, however often it is asked for`() {
        trip()
        val key = keys(3).single()
        assertTrue(change(AlbumChange.Add(id(9), longArrayOf(key, key))))
        assertFalse(change(AlbumChange.Add(id(9), longArrayOf(key))))
        assertEquals(listOf(id(3)), next().assetIds)
    }

    @Test
    fun `adding many photos goes out in commands the server takes`() {
        sync(page(assets = (1..2500).map { asset(it) }, albums = listOf(album(4000))))
        change(AlbumChange.Add(id(4000), keys(*IntArray(2500) { it + 1 })))
        assertEquals(listOf("Trip" to 2500), shown())
        assertEquals(listOf(1000, 1000, 500), sendAll().map { it.assetIds.size })
    }

    @Test
    fun `keeps its changes across a restart`() {
        trip()
        val made = AlbumChange.Create("Summer")
        change(made, AlbumChange.Add(made.album, keys(3)))
        val command = next().commandId
        database.close()

        open()

        assertEquals(listOf("Summer" to 1, "Trip" to 2), shown())
        assertEquals(command, next().commandId)
    }

    @Test
    fun `a sent change shows until the sync that brings it, and once then`() {
        trip()
        val made = AlbumChange.Create("Summer")
        change(made, AlbumChange.Add(made.album, keys(3)), AlbumChange.Remove(id(9), keys(1)))
        val under = changes.beginSync()
        sendAll()
        mirror.apply(parsed(page()), under)
        assertEquals("the sync under way may have missed it", listOf("Summer" to 1, "Trip" to 1), shown())

        val album = """{"id":"${made.album}","name":"Summer","createdAt":"2024-06-05T00:00:00Z"}"""
        val filled = """{"albumId":"${made.album}","assetId":"${id(3)}","addedAt":"2024-06-05T00:00:00Z"}"""
        sync(page(albums = listOf(album), albumAssets = listOf(filled), tombstones = listOf(goneEntry(9, 1))))
        assertEquals(listOf("Summer" to 1, "Trip" to 1), shown())

        // Nothing of the own changes is left to hide what others do.
        sync(page(tombstones = listOf(gone("album", made.album)), albumAssets = listOf(entry(9, 1))))
        assertEquals(listOf("Trip" to 2), shown())
    }

    @Test
    fun `a page that brings an album made here first does not show it twice`() {
        val made = AlbumChange.Create("Summer")
        change(made)
        sync(page(albums = listOf("""{"id":"${made.album}","name":"Summer","createdAt":"2024-06-05T00:00:00Z"}""")))
        assertEquals(listOf("Summer" to 0), shown())
    }

    @Test
    fun `a refusal in the middle of the queue undoes only that change`() {
        trip()
        change(AlbumChange.Rename(id(9), "Lisbon"))
        change(AlbumChange.Remove(id(9), keys(1)))
        change(AlbumChange.Add(id(9), keys(3)))
        changes.sent(next().id)

        assertEquals("assets_not_found", changes.refused(next(), "assets_not_found")?.code)

        assertEquals(listOf("Lisbon" to 3), shown())
        assertEquals(Field.ALBUM_ENTRY to true, next().let { it.field to it.value })
    }

    @Test
    fun `an album the server refuses takes everything done to it along and is reported once`() {
        trip()
        val made = AlbumChange.Create("Summer")
        change(made, AlbumChange.Add(made.album, keys(3)), AlbumChange.Rename(made.album, "Lisbon"))
        changes.enqueue(Change.FAVOURITE, keys(1))

        val refused = checkNotNull(changes.refused(next(), "invalid_album_name"))

        assertEquals("invalid_album_name", refused.code)
        assertNull(refused.leftOut)
        assertEquals(listOf("Trip" to 2), shown())
        assertEquals("what is not of the album goes on", Field.FAVOURITE, next().field)
    }

    @Test
    fun `an album deleted elsewhere is gone with all changes to it`() {
        trip()
        change(AlbumChange.Add(id(9), keys(3)))
        change(AlbumChange.Rename(id(9), "Lisbon"))
        sync(page(tombstones = listOf(gone("album", id(9)))))
        assertEquals(emptyList<Any>(), shown())

        assertEquals("album_not_found", changes.refused(next(), "album_not_found")?.code)
        assertNull(changes.next())
    }

    @Test
    fun `says nothing about an album the user has deleted since`() {
        trip()
        change(AlbumChange.Add(id(9), keys(3)))
        change(AlbumChange.Delete(id(9)))
        assertNull(changes.refused(next(), "album_not_found"))
        assertNull(changes.next())
        // Until the server's page says the same.
        sync(page(tombstones = listOf(gone("album", id(9)))))
        assertEquals(emptyList<Any>(), shown())
    }

    @Test
    fun `deleting what someone else deleted is done`() {
        trip()
        change(AlbumChange.Delete(id(9)))
        assertNull(changes.refused(next(), "album_not_found"))
        assertNull(changes.next())
        assertEquals("the page that says so is on its way", emptyList<Any>(), shown())
    }

    @Test
    fun `making what the server made already is done`() {
        val made = AlbumChange.Create("Summer")
        change(made, AlbumChange.Rename(made.album, "Lisbon"))
        assertNull(changes.refused(next(), "album_exists"))
        assertEquals(listOf("Lisbon" to 0), shown())
        assertEquals(Field.ALBUM_NAME, next().field)
    }

    @Test
    fun `an album gets the photos it can when some are refused`() {
        trip()
        val made = AlbumChange.Create("Summer")
        change(made, AlbumChange.Add(made.album, keys(1, 2, 3)))
        changes.sent(next().id)
        val before = next()

        val refused = checkNotNull(changes.refused(before, "asset_trashed", listOf(id(2))))

        assertEquals(LeftOut("Summer", 1), refused.leftOut)
        assertEquals(listOf(1, 3), within(made.album))
        assertEquals(before.commandId to listOf(id(1), id(3)), next().let { it.commandId to it.assetIds })
    }

    @Test
    fun `a change of which all photos are refused is undone, and told unless they are gone`() {
        trip()
        for ((code, told) in listOf("asset_trashed" to true, "assets_not_found" to false)) {
            change(AlbumChange.Add(id(9), keys(3)))
            val refused = changes.refused(next(), code, listOf(id(3)))
            assertEquals(RefusedChange(code).takeIf { told }, refused)
            assertEquals(listOf("Trip" to 2), shown())
            assertNull(changes.next())
        }
    }

    @Test
    fun `an answer that names other photos does not loop`() {
        trip()
        change(AlbumChange.Add(id(9), keys(3)))
        changes.refused(next(), "assets_not_found", listOf(id(77)))
        assertNull(changes.next())
    }

    @Test
    fun `photos that leave the library leave the album`() {
        trip()
        val made = AlbumChange.Create("Summer")
        change(made, AlbumChange.Add(made.album, keys(1, 3)))
        sync(page(tombstones = listOf(gone("asset", id(1)))))
        assertEquals(listOf("Summer" to 1, "Trip" to 1), shown())
        sync(page(tombstones = listOf(gone("library", PERSONAL))))
        assertEquals(listOf("Summer" to 0, "Trip" to 0), shown())
    }

    @Test
    fun `a trashed photo leaves the album and returns when it is restored`() {
        trip()
        changes.enqueue(Change.TRASH, keys(1))
        assertEquals(listOf("Trip" to 1), shown())
        changes.enqueue(Change.RESTORE, keys(1))
        assertEquals(listOf("Trip" to 2), shown())
    }

    @Test
    fun `a new rendition is another cover`() {
        assertEquals(Cover(1, byteArrayOf(1)), Cover(1, byteArrayOf(1)))
        assertNotEquals(Cover(1, byteArrayOf(1)), Cover(1, byteArrayOf(2)))
        assertNotEquals(Cover(1, null), Cover(2, null))
    }
}
