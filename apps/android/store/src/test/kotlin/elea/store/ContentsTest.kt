package elea.store

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private val DOCUMENT = PhotoContent.DOCUMENT
private val RECEIPT = PhotoContent.RECEIPT
private val HANDWRITING = PhotoContent.HANDWRITING

/** What photos show and what users say of it, on the way to the server and back. */
class ContentsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var changes: Changes

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        changes = Changes(database)
    }

    @After
    fun close() = database.close()

    private fun sync(vararg assets: String) =
        Mirror(database).apply(parsed(page(assets.toList(), listOf(library()))), changes.beginSync())

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun keys(vararg numbers: Int) = numbers.map(::key).toLongArray()

    private fun shows(number: Int) = database.look { readAsset(it, key(number)) }?.contents

    private fun held(collection: PhotoCollection): List<Int> =
        database.scan { connection ->
            val shown = readTimeline(connection, TimelineView.LIBRARY, Scope.ALL, Subject(collection = collection))
            (0 until shown.size).map { at ->
                connection
                    .query("SELECT id FROM assets WHERE key = ?", shown.key(at)) { it.getText(0) }
                    .single()
                    .takeLast(4)
                    .toInt(16)
            }
        }

    /** What the server is sent, one command after the other; it takes them all. */
    private fun sent(): List<JsonElement> =
        generateSequence { changes.next() }.onEach { changes.sent(it.id) }.map { it.command() }.toList()

    private fun command(
        content: String,
        belongs: Boolean,
        vararg assets: Int,
    ) = Json.parseToJsonElement(
        """{"type":"setContent","assetIds":${assets.map { "\"${id(it)}\"" }},"content":"$content","belongs":$belongs}""",
    )

    @Test
    fun `what is no receipt leaves the receipts at once, and stays away once the server agrees`() {
        sync(asset(1, traits = setOf("receipt")), asset(2, traits = setOf("receipt")), asset(3))

        val undo = changes.deny(RECEIPT, keys(1, 3))

        assertEquals("one that is none already is left out", 1, undo?.count)
        assertEquals(listOf(2), held(PhotoCollection.RECEIPTS))
        assertEquals(listOf(command("receipt", false, 1)), sent())
        assertEquals("before a sync brings it", listOf(2), held(PhotoCollection.RECEIPTS))
        sync(asset(1))
        assertEquals(listOf(2), held(PhotoCollection.RECEIPTS))
        assertEquals("nothing is left on top", 0, database.look { it.query("SELECT 1 FROM changes") {} }.size)
    }

    @Test
    fun `a page that was on its way does not bring back what was taken out`() {
        sync(asset(1, traits = setOf("receipt", "handwriting")))
        changes.deny(RECEIPT, keys(1))
        sync(asset(1, traits = setOf("receipt", "handwriting"), caption = "new"))
        assertEquals(setOf(HANDWRITING), shows(1))
        assertEquals(emptyList<Int>(), held(PhotoCollection.RECEIPTS))
        assertEquals(listOf(1), held(PhotoCollection.HANDWRITING))
    }

    @Test
    fun `undoing says the opposite, also after the server took it`() {
        sync(asset(1, traits = setOf("handwriting")), asset(2, traits = setOf("handwriting")))
        val undo = checkNotNull(changes.deny(HANDWRITING, keys(1, 2)))
        assertEquals(listOf(command("handwriting", false, 1, 2)), sent())

        assertTrue(changes.enqueue(undo))
        assertEquals(setOf(1, 2), held(PhotoCollection.HANDWRITING).toSet())
        assertEquals(listOf(command("handwriting", true, 1, 2)), sent())
        assertFalse("it is so already", changes.enqueue(undo))
    }

    @Test
    fun `undoing leaves what somebody has said since, and what is in the trash`() {
        sync(*(1..3).map { asset(it, traits = setOf("handwriting")) }.toTypedArray())
        val undo = checkNotNull(changes.deny(HANDWRITING, keys(1, 2, 3)))
        changes.recognise(key(2), setOf(HANDWRITING))
        changes.enqueue(Change.TRASH, keys(3))
        sent()
        assertTrue(changes.enqueue(undo))
        assertEquals(listOf(command("handwriting", true, 1)), sent())
    }

    @Test
    fun `a photo is said to show several things and others no more`() {
        sync(asset(1, traits = setOf("document", "qrCode", "selfie")))
        val undo = changes.recognise(key(1), setOf(HANDWRITING, PhotoContent.ILLUSTRATION))
        assertEquals(1, undo?.count)
        assertEquals(setOf(HANDWRITING, PhotoContent.ILLUSTRATION), shows(1))
        assertEquals("nobody corrects a code", listOf(1), held(PhotoCollection.QR_CODES))
        assertEquals(listOf(1), held(PhotoCollection.SELFIES))
        assertEquals(
            listOf(command("document", false, 1), command("handwriting", true, 1), command("illustration", true, 1)),
            sent(),
        )
        assertTrue(changes.enqueue(checkNotNull(undo)))
        assertEquals(setOf(DOCUMENT), shows(1))
        assertNull("it is so already", changes.recognise(key(1), setOf(DOCUMENT)))
    }

    @Test
    fun `what is no receipt does not turn into the document it was found to be as well`() {
        sync(asset(1, traits = setOf("receipt")))
        val undo = checkNotNull(changes.recognise(key(1), emptySet()))
        assertEquals(emptySet<PhotoContent>(), shows(1))
        assertEquals(listOf(command("document", false, 1), command("receipt", false, 1)), sent())

        changes.enqueue(undo)
        assertEquals("the rest never showed", listOf(command("receipt", true, 1)), sent())
    }

    @Test
    fun `a receipt that is said to be a document needs no such care`() {
        sync(asset(1, traits = setOf("receipt")), asset(2, traits = setOf("receipt", "document")))
        changes.recognise(key(1), setOf(DOCUMENT))
        changes.recognise(key(2), emptySet())
        assertEquals(
            listOf(
                command("document", true, 1),
                command("receipt", false, 1),
                command("document", false, 2),
                command("receipt", false, 2),
            ),
            sent(),
        )
    }

    @Test
    fun `a document that becomes a receipt is found there alone, as on the server`() {
        sync(asset(1, traits = setOf("document")))
        val undo = checkNotNull(changes.recognise(key(1), setOf(DOCUMENT, RECEIPT)))
        assertEquals(setOf(RECEIPT), shows(1))
        assertEquals(emptyList<Int>(), held(PhotoCollection.DOCUMENTS))
        changes.enqueue(undo)
        assertEquals(setOf(DOCUMENT), shows(1))

        changes.recognise(key(1), setOf(RECEIPT))
        changes.recognise(key(1), setOf(DOCUMENT, RECEIPT))
        assertEquals("somebody says it is both", setOf(DOCUMENT, RECEIPT), shows(1))
    }

    @Test
    fun `nothing is said of videos, of what is in the trash or gone`() {
        sync(
            asset(1, kind = "video", traits = setOf("receipt")),
            asset(2, trashedAt = "2024-06-02T00:00:00Z", traits = setOf("receipt")),
        )
        assertNull(changes.deny(RECEIPT, keys(1, 2) + 4711))
        assertNull(changes.recognise(key(1), setOf(DOCUMENT)))
        assertNull(changes.recognise(key(2), setOf(DOCUMENT)))
        assertNull(changes.recognise(4711, setOf(DOCUMENT)))
        assertNull(changes.next())
        assertNull("no user asks what a video shows", shows(1))
    }

    @Test
    fun `many photos go out in commands the server takes`() {
        sync(*(1..1500).map { asset(it, traits = setOf("receipt")) }.toTypedArray())
        assertEquals(1500, changes.deny(RECEIPT, keys(*(1..1500).toList().toIntArray()))?.count)
        val sizes = generateSequence { changes.next() }.onEach { changes.sent(it.id) }.map { it.assetIds.size }.toList()
        assertEquals(listOf(1000, 500), sizes)
    }

    @Test
    fun `what the server refuses shows again and says why`() {
        sync(asset(1, traits = setOf("receipt")), asset(2, traits = setOf("receipt")))
        changes.deny(RECEIPT, keys(1, 2))
        val refused = changes.refused(checkNotNull(changes.next()), ASSETS_NOT_FOUND, listOf(id(1)))
        assertEquals(LeftOut(album = null, count = 1), refused?.leftOut)
        assertEquals("the others go on", listOf(1), held(PhotoCollection.RECEIPTS))
        assertEquals("invalid_request", changes.refused(checkNotNull(changes.next()), "invalid_request")?.code)
        assertEquals(setOf(1, 2), held(PhotoCollection.RECEIPTS).toSet())
    }

    @Test
    fun `it is known once the server has told of one photo`() {
        sync(asset(1, tellsContents = false))
        assertFalse(database.look(::tellsContents))
        assertNull(shows(1))
        sync(asset(2))
        assertTrue(database.look(::tellsContents))
        assertEquals("nothing was found in it before", emptySet<PhotoContent>(), shows(1))
    }

    @Test
    fun `a store from before keeps what it shows and reads everything once more`() {
        val file = folder.root.resolve("old.sqlite")
        Database(file, MIGRATIONS.take(20)).use { old ->
            old.write {
                it.run(
                    """
                    INSERT INTO assets (key, id, library_id, server_library_id, contributor_id, is_video, taken_at,
                        created_at, display, primary_resource_id, server_favourite, server_archived, server_trashed,
                        generation, traits)
                    VALUES (1, ?1, ?2, ?2, ?3, 0, 0, 0, 'processed', 'r', 0, 0, 0, 0, ${Trait.SELFIE})
                    """,
                    id(1),
                    PERSONAL,
                    ME,
                )
                it.run("INSERT INTO libraries (id, kind, generation) VALUES (?, 'personal', 0)", PERSONAL)
                it.run("UPDATE sync_state SET cursor = 'end', complete = 1, tells_collections = 1")
            }
        }
        Database(file).use { updated ->
            val before = updated.scan { readCollections(it, Scope.ALL) }
            assertEquals(listOf(PhotoCollection.SELFIES), before.all?.map { it.collection })
            assertFalse("there may be more", before.complete)
            assertNull(Mirror(updated).cursor())
            Changes(updated).enqueue(Change.FAVOURITE, longArrayOf(1))
            assertNotNull(updated.scan { readCollections(it, Scope.ALL) }.all?.singleOrNull())

            val page = page(listOf(asset(1, traits = setOf("selfie", "receipt"))), listOf(library()))
            Mirror(updated).apply(parsed(page), Changes(updated).beginSync())
            val after = updated.scan { readCollections(it, Scope.ALL) }
            val held = listOf(PhotoCollection.TAKEN_BY_ME, PhotoCollection.SELFIES, PhotoCollection.RECEIPTS)
            assertEquals(held, after.all?.map { it.collection })
            assertTrue(after.complete)
        }
    }
}
