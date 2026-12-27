package elea.store

import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

/** What hiding does to the store and the queue, against the pages of a server. */
class HidingTest {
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

    private fun sync(
        page: String,
        number: Long = changes.beginSync(),
    ) = mirror.apply(parsed(page), number)

    private fun arrive(vararg assets: String) =
        sync(page(assets = assets.toList(), libraries = listOf(library(), library(SHARED, "shared"))))

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun hide(vararg numbers: Int) = changes.hide(numbers.map(::key).toLongArray())

    private fun ids(view: TimelineView = TimelineView.LIBRARY) =
        database.scan { connection ->
            val timeline = readTimeline(connection, view)
            (0 until timeline.size)
                .flatMap { at ->
                    connection.query("SELECT id FROM assets WHERE key = ?", timeline.key(at)) { it.getText(0) }
                }.map { it.takeLast(4).toInt(16) }
                .sorted()
        }

    private fun next() = checkNotNull(changes.next())

    private fun facts(vararg numbers: Int) = database.look { readHidingFacts(it, numbers.map(::id)) }

    @Test
    fun `a photo that is hidden is nowhere at once, not in the trash either`() {
        arrive(asset(1), asset(2, archived = true), asset(3))
        assertNotNull(hide(1, 2))

        assertEquals(listOf(3), ids())
        listOf(TimelineView.ARCHIVE, TimelineView.TRASH).forEach { assertEquals(emptyList<Int>(), ids(it)) }
        val command = next().command()
        assertEquals("hide", command.getValue("type").jsonPrimitive.content)
        assertEquals(
            setOf(id(1), id(2)),
            command.getValue("assetIds").jsonArray.mapTo(HashSet()) { it.jsonPrimitive.content },
        )
    }

    @Test
    fun `it stays away while the server is told and until the sync brings it`() {
        arrive(asset(1), asset(2))
        hide(1)
        val under = changes.beginSync()
        changes.sent(next().id)
        sync(page(assets = listOf(asset(1, favourite = true))), under)
        assertEquals("the sync under way may have missed it", listOf(2), ids())

        sync(page(tombstones = listOf(gone("asset", id(1)))))
        assertEquals(listOf(2), ids())
        assertNull(changes.next())
    }

    @Test
    fun `hides nothing that is gone, in the trash or hidden already`() {
        arrive(asset(1), asset(2, trashedAt = "2024-06-02T00:00:00Z"))
        assertNull(hide(2))
        assertNull(changes.hide(longArrayOf(4711)))
        assertNotNull(hide(1))
        assertNull(hide(1))
        assertEquals(1, changes.waiting())
    }

    @Test
    fun `the rest of a stack and what has the same file go along`() {
        val file = "%064x".format(99)
        sync(
            page(
                libraries = listOf(library(), library(SHARED, "shared")),
                stacks = listOf(stack(50, keyAsset = 1), stack(51, keyAsset = 5, library = SHARED)),
                assets =
                    listOf(
                        asset(1, stack = 50),
                        asset(2, stack = 50, sha256 = file),
                        asset(4, library = SHARED, stack = 51, sha256 = file),
                        asset(5, library = SHARED, stack = 51),
                        asset(6),
                    ),
            ),
        )
        val facts = facts(1)
        assertEquals("files, not copies of one", 2, facts.along)
        assertEquals(2, facts.inSharedLibrary)

        hide(1)
        assertEquals(listOf(6), ids())
        assertEquals("in one command", setOf(1, 2, 4, 5).mapTo(HashSet(), ::id), next().assetIds.toSet())
    }

    @Test
    fun `tells what is in the shared library, and what of it the user brought`() {
        arrive(asset(1), asset(2, library = SHARED), asset(3, library = SHARED, contributor = BEN))

        val facts = facts(1, 2, 3)
        assertEquals(0, facts.along)
        assertEquals(2, facts.inSharedLibrary)
        assertArrayEquals(longArrayOf(key(2)), facts.contributed)
        assertNull("only the server knows", facts.leavingAlbums)
    }

    @Test
    fun `many go out in commands the server takes, what belongs together in one`() {
        val pairs = (1..600).flatMap { listOf(asset(it, stack = 5000 + it), asset(1000 + it, stack = 5000 + it)) }
        sync(page(assets = pairs, stacks = (1..600).map { stack(5000 + it, keyAsset = it) }))
        val undo = checkNotNull(hide(*(1..600).toList().toIntArray()))
        assertEquals(emptyList<Int>(), ids())

        assertEquals(2, changes.waiting())
        val hidden =
            (1..2).map {
                val change = next()
                changes.sent(change.id)
                change.assetIds
            }
        assertEquals(1200, hidden.sumOf { it.size })
        hidden.forEach { command ->
            val numbers = command.mapTo(HashSet()) { it.takeLast(4).toInt(16) }
            assertEquals(emptyList<Int>(), numbers.filter { (if (it > 1000) it - 1000 else it + 1000) !in numbers })
        }

        changes.enqueue(undo)
        assertEquals("all of them come back", 600, ids().size)
        assertEquals(2, changes.waiting())
    }

    @Test
    fun `undo shows it again at once and names the command it takes back`() {
        arrive(asset(1), asset(2))
        val undo = checkNotNull(hide(1))
        val hidden = next()
        changes.enqueue(undo)
        assertEquals(listOf(1, 2), ids())

        changes.sent(hidden.id)
        val command = next().command()
        assertEquals(setOf("type", "commandId"), command.keys)
        assertEquals("undoHide", command.getValue("type").jsonPrimitive.content)
        assertEquals(hidden.commandId, command.getValue("commandId").jsonPrimitive.content)
    }

    @Test
    fun `undo after the sync took it away waits for the server to bring it back`() {
        arrive(asset(1))
        val undo = checkNotNull(hide(1))
        changes.sent(next().id)
        sync(page(tombstones = listOf(gone("asset", id(1)))))

        changes.enqueue(undo)
        changes.sent(next().id)
        sync(page(assets = listOf(asset(1))))
        assertEquals(listOf(1), ids())
        assertNull(changes.next())
    }

    @Test
    fun `what the server refuses to hide is shown again, and its undo is dropped`() {
        arrive(asset(1), asset(2))
        val undo = checkNotNull(hide(1, 2))
        assertEquals("one of two is gone", 1, changes.refused(next(), ASSETS_NOT_FOUND, listOf(id(2)))?.leftOut?.count)
        assertEquals(listOf(id(1)), next().assetIds)
        assertEquals(listOf(2), ids())

        changes.enqueue(undo)
        assertNull("the user has taken it back", changes.refused(next(), ASSETS_NOT_FOUND))
        assertEquals(listOf(1, 2), ids())
        assertEquals(0, changes.waiting())
    }

    @Test
    fun `a photo hidden after it was put into the trash comes back into the trash`() {
        arrive(asset(1))
        val undo = checkNotNull(hide(1))
        sync(page(assets = listOf(asset(1, trashedAt = "2024-06-02T00:00:00Z"))))
        assertEquals("trashed elsewhere meanwhile", emptyList<Int>(), ids(TimelineView.TRASH))
        changes.enqueue(undo)
        assertEquals(listOf(1), ids(TimelineView.TRASH))
    }

    @Test
    fun `a file being added again is not told to be there while its photo is hidden`() {
        val file = "%064x".format(7)
        arrive(asset(1, sha256 = file))
        assertNotNull(database.look { readKnown(it, listOf(file)) }.values.firstOrNull())
        hide(1)
        assertNull(database.look { readKnown(it, listOf(file)) }.values.firstOrNull())
    }
}
