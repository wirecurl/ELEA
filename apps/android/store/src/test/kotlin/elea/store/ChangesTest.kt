package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import mockwebserver3.SocketEffect
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.IOException
import java.util.UUID
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** The queue on its own, against the pages of a server. */
class ChangesTest {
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
        vararg assets: String,
        number: Long = changes.beginSync(),
        hasMore: Boolean = false,
    ) = mirror.apply(parsed(page(assets = assets.toList(), hasMore = hasMore)), number)

    private fun keys(vararg numbers: Int) =
        database.look { connection ->
            numbers
                .map { number ->
                    connection.query("SELECT key FROM assets WHERE id = ?", id(number)) { it.getLong(0) }.single()
                }.toLongArray()
        }

    /** The assets for which the field holds, by number. */
    private fun shown(field: String) =
        database.look {
            it.query("SELECT id FROM assets WHERE $field = 1 ORDER BY id") { row ->
                row.getText(0).takeLast(4).toInt(16)
            }
        }

    private fun next() = checkNotNull(changes.next())

    private fun refuse() = checkNotNull(changes.refused(next(), "assets_not_found")).code

    @Test
    fun `a change shows at once and waits for the server`() {
        sync(asset(1), asset(2, favourite = true), asset(3))

        assertTrue(changes.enqueue(Change.FAVOURITE, keys(1, 2)))

        assertEquals(listOf(1, 2), shown("favourite"))
        assertEquals("what is so already is left out", listOf(id(1)), next().assetIds)
        assertEquals(1, changes.waiting())
    }

    @Test
    fun `a change of nothing is none`() {
        sync(asset(1))
        assertFalse(changes.enqueue(Change.RESTORE, keys(1)))
        assertFalse(changes.enqueue(Change.TRASH, longArrayOf()))
        assertFalse("an asset that left the library", changes.enqueue(Change.TRASH, longArrayOf(4711)))
        assertNull(changes.next())
    }

    @Test
    fun `goes out in order under ids that stay`() {
        sync(asset(1))
        changes.enqueue(Change.TRASH, keys(1))
        changes.enqueue(Change.RESTORE, keys(1))
        assertEquals(emptyList<Int>(), shown("trashed"))

        val first = next()
        assertEquals(Field.TRASHED to true, first.field to first.value)
        assertEquals(7, UUID.fromString(first.commandId).version())

        changes = Changes(database)
        assertEquals("the same after a restart", first.commandId, next().commandId)
        changes.sent(first.id)
        val second = next()
        assertEquals(Field.TRASHED to false, second.field to second.value)
        assertNotEquals(first.commandId, second.commandId)
    }

    @Test
    fun `a change of many assets goes out in commands the server takes`() {
        sync(*(1..2500).map { asset(it) }.toTypedArray())
        changes.enqueue(Change.ARCHIVE, keys(*(1..2500).toList().toIntArray()))

        assertEquals(2500, shown("archived").size)
        val sizes = List(3) { next().also { changes.sent(it.id) }.assetIds.size }
        assertEquals(listOf(1000, 1000, 500), sizes)
        assertNull(changes.next())
    }

    @Test
    fun `a refused change is undone, those after it keep their effect`() {
        sync(asset(1), asset(2, archived = true))
        changes.enqueue(Change.FAVOURITE, keys(1, 2))
        changes.enqueue(Change.ARCHIVE, keys(1))

        refuse()

        assertEquals(emptyList<Int>(), shown("favourite"))
        assertEquals(listOf(1, 2), shown("archived"))
        assertEquals(Field.ARCHIVED, next().field)
    }

    @Test
    fun `undoing returns to what the server says now, not to what was`() {
        sync(asset(1))
        changes.enqueue(Change.FAVOURITE, keys(1))
        sync(asset(1, favourite = true))

        refuse()

        assertEquals(listOf(1), shown("favourite"))
    }

    @Test
    fun `of two changes of one field the latest shows, also when the first is refused`() {
        sync(asset(1))
        changes.enqueue(Change.FAVOURITE, keys(1))
        changes.enqueue(Change.UNFAVOURITE, keys(1))
        assertEquals(emptyList<Int>(), shown("favourite"))
        refuse()
        assertEquals(emptyList<Int>(), shown("favourite"))
        refuse()
        assertEquals(emptyList<Int>(), shown("favourite"))
    }

    @Test
    fun `a page from before the change does not take it back`() {
        sync(asset(1))
        changes.enqueue(Change.TRASH, keys(1))
        val under = changes.beginSync()
        changes.sent(next().id)

        sync(asset(1), number = under)
        assertEquals("the sync under way may have missed it", listOf(1), shown("trashed"))

        sync(asset(1, trashedAt = "2024-06-02T00:00:00Z"))
        assertEquals(listOf(1), shown("trashed"))
        // Restored by someone else since; nothing of the own change is left to hide it.
        sync(asset(1))
        assertEquals(emptyList<Int>(), shown("trashed"))
    }

    @Test
    fun `a sent change stays until the last page of the sync that brings it`() {
        sync(asset(1), asset(2))
        changes.enqueue(Change.FAVOURITE, keys(1, 2))
        changes.sent(next().id)
        val number = changes.beginSync()

        sync(asset(1, favourite = true), number = number, hasMore = true)
        assertEquals(listOf(1, 2), shown("favourite"))
        sync(number = number)
        assertEquals("the server took it back meanwhile", listOf(1), shown("favourite"))
    }

    @Test
    fun `what was sent before a restart shows until the next sync`() {
        sync(asset(1))
        repeat(5) { changes.beginSync() }
        changes.enqueue(Change.FAVOURITE, keys(1))
        changes.sent(next().id)

        changes = Changes(database)
        assertEquals(listOf(1), shown("favourite"))
        assertNull(changes.next())

        sync(asset(1, favourite = true))
        sync(asset(1))
        assertEquals(emptyList<Int>(), shown("favourite"))
    }

    private fun seen(number: Int) = checkNotNull(database.look { readAsset(it, keys(number).single()) })

    @Test
    fun `a caption shows at once, the latest one, and goes back to the server's when refused`() {
        sync(asset(1, caption = "Sea"), asset(2))
        val key = keys(1).single()
        assertFalse("it is that already", changes.caption(key, "Sea"))
        assertFalse(changes.caption(4711, "Nobody"))
        assertNull(changes.next())

        assertTrue(changes.caption(key, "Mountains"))
        assertTrue(changes.caption(key, null))
        assertNull(seen(1).caption)
        assertTrue(changes.caption(key, "Lake\nat noon"))
        assertEquals("Lake\nat noon", seen(1).caption)
        assertNull(seen(2).caption)

        val under = changes.beginSync()
        changes.sent(next().id)
        sync(asset(1, caption = "Someone else's"), asset(2), number = under)
        assertEquals("what waits stays on top", "Lake\nat noon", seen(1).caption)

        changes.refused(next(), "asset_trashed")
        changes.refused(next(), "asset_trashed")
        assertEquals("the one before them was taken", "Mountains", seen(1).caption)
        sync(asset(1, caption = "Mountains"), asset(2))
        sync(asset(1, caption = "Hills"), asset(2))
        assertEquals("Hills", seen(1).caption)
    }

    @Test
    fun `what is gone or in the trash is left out and the others keep the change`() {
        for ((change, field) in listOf(Change.FAVOURITE to "favourite", Change.ARCHIVE to "archived")) {
            sync(asset(1), asset(2), asset(3), asset(4))
            changes.enqueue(change, keys(1, 2, 3))
            val before = next()

            val gone = checkNotNull(changes.refused(before, "assets_not_found", listOf(id(1))))

            assertEquals("assets_not_found" to LeftOut(null, 1), gone.code to gone.leftOut)
            assertEquals(before.commandId to listOf(id(2), id(3)), next().let { it.commandId to it.assetIds })
            assertEquals(listOf(2, 3), shown(field))
            assertEquals(LeftOut(null, 1), changes.refused(next(), "asset_trashed", listOf(id(3)))?.leftOut)
            assertEquals(listOf(2), shown(field))
            changes.sent(next().id)
            assertNull(changes.next())
        }
    }

    @Test
    fun `a change of nothing but what is gone is undone without a word`() {
        sync(asset(1), asset(2), asset(3))
        changes.enqueue(Change.FAVOURITE, keys(1, 2))
        changes.enqueue(Change.ARCHIVE, keys(3))
        assertNull(changes.refused(next(), "assets_not_found", listOf(id(1), id(2))))
        assertEquals(emptyList<Int>(), shown("favourite"))
        assertEquals("the next one goes on", listOf(id(3)), next().assetIds)
        assertEquals(
            "what is in the trash is still there",
            "asset_trashed",
            changes.refused(next(), "asset_trashed", listOf(id(3)))?.code,
        )
        assertNull(changes.next())
    }

    @Test
    fun `when what is left of a change is gone as well, that is not told again`() {
        sync(asset(1), asset(2))
        changes.enqueue(Change.FAVOURITE, keys(1, 2))
        assertEquals(LeftOut(null, 1), changes.refused(next(), "assets_not_found", listOf(id(1)))?.leftOut)
        assertNull(changes.refused(next(), "assets_not_found", listOf(id(2))))
        assertNull(changes.next())
    }

    @Test
    fun `a refusal for another reason, or for other assets, is of the whole change`() {
        sync(asset(1), asset(2))
        for ((code, asset) in listOf("delete_forbidden" to 1, "assets_not_found" to 9)) {
            changes.enqueue(Change.FAVOURITE, keys(1, 2))
            val refused = checkNotNull(changes.refused(next(), code, listOf(id(asset))))
            assertEquals(code to null, refused.code to refused.leftOut)
            assertEquals(emptyList<Int>(), shown("favourite"))
            assertNull(changes.next())
        }
    }

    @Test
    fun `trashing what is gone already is done without a word`() {
        sync(asset(1), asset(2), asset(3))
        changes.enqueue(Change.TRASH, keys(1))
        changes.enqueue(Change.TRASH, keys(2, 3))
        assertNull(changes.refused(next(), "assets_not_found", listOf(id(1))))

        val before = next()
        assertNull(changes.refused(before, "assets_not_found", listOf(id(2))))

        assertEquals(before.commandId to listOf(id(3)), next().let { it.commandId to it.assetIds })
        assertEquals("they stay away until the sync takes them", listOf(1, 2, 3), shown("trashed"))
        val sync = changes.beginSync()
        val gone = listOf(gone("asset", id(1)), gone("asset", id(2)))
        mirror.apply(parsed(page(tombstones = gone)), sync)
        assertEquals(listOf(3), shown("trashed"))
    }

    @Test
    fun `a photo that was deleted while it was to be restored is told of`() {
        val trashed = "2024-06-02T00:00:00Z"
        sync(asset(1, trashedAt = trashed), asset(2, trashedAt = trashed))
        changes.enqueue(Change.RESTORE, keys(1, 2))
        assertEquals(LeftOut(null, 1), changes.refused(next(), "assets_not_found", listOf(id(1)))?.leftOut)
        assertEquals(listOf(1), shown("trashed"))
        assertEquals(listOf(id(2)), next().assetIds)
        assertEquals("assets_not_found", changes.refused(next(), "assets_not_found", listOf(id(2)))?.code)
    }

    @Test
    fun `the file a pair shows changes at once and goes back when refused`() {
        fun pair(at: Int) = listOf(resource(at), resource(at + 1, "alternatePhoto", raw = true))
        sync(asset(1, resources = pair(0x11)), asset(2, resources = pair(0x21), display = "raw"))
        assertFalse("it does already", changes.enqueue(Change.SHOW_RAW, keys(2)))
        changes.enqueue(Change.SHOW_RAW, keys(1, 2))

        assertEquals(listOf(id(1)), next().assetIds)
        assertEquals(true to id(0x12), seen(1).showsRaw to seen(1).shown.id)
        changes.enqueue(Change.SHOW_PROCESSED, keys(1, 2))
        assertEquals(false to id(0x21), seen(2).showsRaw to seen(2).shown.id)

        changes.refused(next(), "no_raw")
        changes.refused(next(), "asset_trashed")
        assertEquals(listOf(false, true), listOf(seen(1).showsRaw, seen(2).showsRaw))
    }

    @Test
    fun `an asset that comes back with a resync still shows the queued change`() {
        sync(asset(1))
        changes.enqueue(Change.ARCHIVE, keys(1))
        mirror.apply(parsed(page(tombstones = listOf(gone("asset", id(1))))), changes.beginSync())
        mirror.beginResync()
        sync(asset(1))
        assertEquals(listOf(1), shown("archived"))
    }
}

/** Moving between the libraries, as the queue shows it and against what the server says meanwhile. */
class MovingTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var mirror: Mirror
    private lateinit var changes: Changes
    private val trashed = "2024-06-02T00:00:00Z"

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        mirror = Mirror(database)
        changes = Changes(database)
        join()
    }

    @After
    fun close() = database.close()

    private fun join() = apply(page(libraries = listOf(library(), library(SHARED, "shared"))))

    private fun apply(
        page: String,
        number: Long = changes.beginSync(),
    ) = mirror.apply(parsed(page), number)

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun move(
        change: Change,
        vararg numbers: Int,
    ) = changes.enqueue(change, numbers.map(::key).toLongArray())

    private fun shared() =
        database.look {
            it.query("SELECT id FROM assets WHERE library_id = ? ORDER BY id", SHARED) { row ->
                row.getText(0).takeLast(4).toInt(16)
            }
        }

    private fun refusal(move: () -> Unit) = assertThrows(Impossible::class.java) { move() }.code

    private fun sent() = changes.sent(checkNotNull(changes.next()).id)

    @Test
    fun `a move shows at once and goes out without what is there already`() {
        apply(page(assets = listOf(asset(1), asset(2, library = SHARED), asset(3))))

        assertTrue(move(Change.SHARE, 1, 2))

        assertEquals(listOf(1, 2), shared())
        assertEquals(
            """{"target":"shared","assetIds":["${id(1)}"]}""",
            checkNotNull(changes.next()).move().toString(),
        )
        assertFalse("there already", move(Change.SHARE, 2))
        assertTrue(move(Change.UNSHARE, 1))
        assertEquals(listOf(2), shared())
        sent()
        assertEquals(
            """{"target":"personal","assetIds":["${id(1)}"]}""",
            checkNotNull(changes.next()).move().toString(),
        )
    }

    @Test
    fun `only who added a photo moves it back, and one that cannot holds back all`() {
        apply(page(assets = listOf(asset(1, library = SHARED), asset(2, library = SHARED, contributor = BEN))))

        assertEquals("move_forbidden", refusal { move(Change.UNSHARE, 1, 2) })
        assertEquals(listOf(1, 2), shared())
        assertNull(changes.next())

        assertTrue(move(Change.UNSHARE, 1))
        assertEquals(listOf(2), shared())
    }

    @Test
    fun `what someone else added can be shared by whoever has it`() {
        apply(page(assets = listOf(asset(1, contributor = BEN))))
        assertTrue(move(Change.SHARE, 1))
        assertEquals("move_forbidden", refusal { move(Change.UNSHARE, 1) })
    }

    @Test
    fun `nothing moves out of the trash, also when it was only just put there`() {
        apply(page(assets = listOf(asset(1, trashedAt = trashed), asset(2, library = SHARED), asset(3))))
        changes.enqueue(Change.TRASH, longArrayOf(key(2)))

        assertEquals("move_forbidden", refusal { move(Change.SHARE, 1, 3) })
        assertEquals("move_forbidden", refusal { move(Change.UNSHARE, 2) })
        assertFalse("where it is it may stay", move(Change.SHARE, 2))

        changes.enqueue(Change.RESTORE, longArrayOf(key(1)))
        assertTrue(move(Change.SHARE, 1, 3))
    }

    @Test
    fun `without a shared library nothing moves there`() {
        apply(page(assets = listOf(asset(1)), tombstones = listOf(gone("library", SHARED))))
        assertEquals("shared_library_not_found", refusal { move(Change.SHARE, 1) })
    }

    @Test
    fun `a refused move goes back to where the server has the photo now`() {
        apply(page(assets = listOf(asset(1), asset(2, library = SHARED))))
        move(Change.SHARE, 1)
        move(Change.UNSHARE, 2)

        checkNotNull(changes.refused(checkNotNull(changes.next()), "move_forbidden", listOf(id(1))))
        assertEquals(emptyList<Int>(), shared())
        assertEquals("nothing is sent again without the photo", id(2), checkNotNull(changes.next()).assetIds.single())
        checkNotNull(changes.refused(checkNotNull(changes.next()), "move_forbidden", listOf(id(2))))
        assertEquals(listOf(2), shared())
        assertNull(changes.next())
    }

    @Test
    fun `a move goes on without what is gone or in the trash`() {
        apply(page(assets = listOf(asset(1), asset(2), asset(3))))
        move(Change.SHARE, 1, 2, 3)
        assertEquals(
            LeftOut(null, 1),
            changes.refused(checkNotNull(changes.next()), "assets_not_found", listOf(id(1)))?.leftOut,
        )
        assertEquals(
            LeftOut(null, 1),
            changes.refused(checkNotNull(changes.next()), "asset_trashed", listOf(id(2)))?.leftOut,
        )
        assertEquals(listOf(3), shared())
        assertEquals(listOf(id(3)), checkNotNull(changes.next()).assetIds)
    }

    @Test
    fun `a page from before the move does not take it back, the one that brings it keeps the photo's key`() {
        apply(
            page(assets = listOf(asset(1)), albums = listOf(album(9)), albumAssets = listOf(entry(9, 1))),
        )
        val key = key(1)
        move(Change.SHARE, 1)
        val under = changes.beginSync()
        sent()
        apply(page(assets = listOf(asset(1))), under)
        assertEquals(listOf(1), shared())

        apply(page(assets = listOf(asset(1, library = SHARED)), tombstones = listOf(gone("asset", id(1)))))
        assertEquals(listOf(1), shared())
        assertEquals("a viewer that shows it stays on it", key, key(1))
        assertEquals(1, database.look(::readAlbums).single().count)

        // Someone took it back on another device since.
        apply(page(assets = listOf(asset(1)), tombstones = listOf(gone("asset", id(1)))))
        assertEquals(emptyList<Int>(), shared())
    }

    @Test
    fun `leaving the shared library shows what was to move there where it still is`() {
        apply(page(assets = listOf(asset(1), asset(2, library = SHARED), asset(3, library = SHARED))))
        move(Change.SHARE, 1)
        move(Change.UNSHARE, 2)

        apply(page(tombstones = listOf(gone("library", SHARED))))

        assertEquals(emptyList<Int>(), shared())
        val left = database.look { it.query("SELECT id, library_id FROM assets") { r -> r.getText(0) to r.getText(1) } }
        assertEquals("the server took along what it still had there", listOf(id(1) to PERSONAL), left)
    }

    @Test
    fun `joining another shared library shows what waits to be moved in that one`() {
        apply(page(assets = listOf(asset(1))))
        move(Change.SHARE, 1)
        val other = id(77)
        apply(page(libraries = listOf(library(other, "shared")), tombstones = listOf(gone("library", SHARED))))
        val now = database.look { it.query("SELECT library_id FROM assets") { row -> row.getText(0) } }
        assertEquals(listOf(other), now)
    }

    @Test
    fun `many photos move in parts the server takes, unless one of them cannot`() {
        val assets = (1..1500).map { asset(it) }
        apply(page(assets = assets + asset(1501, trashedAt = trashed)))
        assertEquals("move_forbidden", refusal { move(Change.SHARE, *(1..1501).toList().toIntArray()) })
        assertEquals(emptyList<Int>(), shared())

        move(Change.SHARE, *(1..1500).toList().toIntArray())
        assertEquals(1500, shared().size)
        assertEquals(1000, checkNotNull(changes.next()).assetIds.size)
    }
}

/** The queue on its way to a server. */
class SendingTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }

    private val server = MockWebServer()
    private val received = CopyOnWriteArrayList<JsonObject>()

    @Volatile
    private var assets = listOf(asset(1), asset(2))
    private val libraries = listOf(library(), library(SHARED, "shared"))

    @Volatile
    private var answer: (JsonObject) -> MockResponse = { MockResponse.Builder().body("{}").build() }

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse =
                    when (request.url.encodedPath) {
                        "/api/commands", "/api/assets/move" -> {
                            val change = Json.parseToJsonElement(request.body?.utf8().orEmpty()).jsonObject
                            received += change
                            answer(change)
                        }

                        else -> {
                            MockResponse.Builder().body(page(assets = assets, libraries = libraries)).build()
                        }
                    }
            }
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun test(block: suspend CoroutineScope.(Library) -> Unit) =
        runBlocking {
            Library
                .open(folder.root, cache, ME, ApiClient(OkHttpClient(), server.url("/"), "secret"), WritingPainter)
                .use {
                    withTimeout(20.seconds) { block(it) }
                }
        }

    private fun refusal(
        status: Int,
        code: String,
        vararg assets: Int = intArrayOf(1),
    ): (JsonObject) -> MockResponse =
        {
            MockResponse
                .Builder()
                .code(status)
                .body("""{"error":"$code","message":"","assetIds":[${assets.joinToString { "\"${id(it)}\"" }}]}""")
                .build()
        }

    private suspend fun Library.all(): LongArray {
        val timeline = timeline(TimelineView.LIBRARY).first { it.size > 0 }
        return LongArray(timeline.size, timeline::key)
    }

    private suspend fun Library.sent() = status.first { it.waiting == 0 }

    private suspend fun Library.favourites() = timeline(TimelineView.FAVOURITES).first().size

    @Test
    fun `sends each change as the command the server knows`() {
        assets = listOf(asset(1), asset(2, caption = "Old", stack = 90))
        test { library ->
            library.refresh()
            val keys = library.all().copyOf(1)
            Change.entries.filter { it.field != Field.SHARED }.forEach { library.change(it, keys) }
            library.setCaption(keys.single(), " The \"sea\" ")
            library.setCaption(keys.single(), " ")
            library.sent()
        }
        val many = "\"assetIds\":[\"${id(2)}\"]"
        val one = "\"assetId\":\"${id(2)}\""
        assertEquals(
            listOf(
                """{"type":"setFavourite","favourite":true,$many}""",
                """{"type":"setFavourite","favourite":false,$many}""",
                """{"type":"setArchived","archived":true,$many}""",
                """{"type":"setArchived","archived":false,$many}""",
                """{"type":"trash",$many}""",
                """{"type":"restore",$many}""",
                """{"type":"setDisplay","display":"raw",$many}""",
                """{"type":"setDisplay","display":"processed",$many}""",
                """{"type":"setStackKey",$one}""",
                """{"type":"setCaption","caption":"The \"sea\"",$one}""",
                """{"type":"setCaption","caption":null,$one}""",
            ),
            received.map { it.getValue("command").toString() },
        )
    }

    @Test
    fun `a change made offline is sent under the same id once the server is back, also by the next process`() {
        test { library ->
            library.refresh()
            answer = { MockResponse.Builder().onResponseStart(SocketEffect.CloseSocket()).build() }
            library.change(Change.FAVOURITE, library.all())
            assertEquals(2, library.favourites())
            library.status.first { it.problem == Problem.OFFLINE }
            assertEquals(1, library.status.value.waiting)
        }
        answer = { MockResponse.Builder().body("{}").build() }
        test { library ->
            assertEquals(2, library.favourites())
            library.sent()
        }
        assertTrue(received.size >= 2)
        assertEquals(1, received.map { it.getValue("id") }.toSet().size)
    }

    @Test
    fun `a struggling server and a hotel's sign-in page keep the change waiting`() =
        test { library ->
            library.refresh()
            for (away in listOf(
                refusal(503, "unavailable"),
                refusal(429, "slow_down"),
                { MockResponse.Builder().body("<html>").build() },
            )) {
                answer = away
                library.change(Change.FAVOURITE, library.all())
                val before = received.size
                while (received.size == before) delay(10)
                assertNull(withTimeoutOrNull(100.milliseconds) { library.refused.first() })
                assertEquals(1, library.status.value.waiting)
                assertEquals(2, library.favourites())
                answer = { MockResponse.Builder().body("{}").build() }
                library.refresh()
                library.sent()
                library.change(Change.UNFAVOURITE, library.all())
                library.sent()
            }
        }

    @Test
    fun `a refusal undoes the change and says why`() =
        test { library ->
            library.refresh()
            answer = refusal(409, "asset_trashed", 1, 2)
            library.change(Change.FAVOURITE, library.all())

            assertEquals("asset_trashed", library.refused.first().code)
            assertEquals(0, library.favourites())
            assertEquals(0, library.status.value.waiting)
            assertEquals(1, received.size)
        }

    private suspend fun Library.shared() = timeline(TimelineView.LIBRARY, Scope.SHARED).first().size

    @Test
    fun `a move made offline goes out once the server is back, after what was changed before it`() {
        test { library ->
            library.refresh()
            answer = { MockResponse.Builder().onResponseStart(SocketEffect.CloseSocket()).build() }
            library.change(Change.FAVOURITE, library.all())
            assertTrue(library.change(Change.SHARE, library.all()))
            library.status.first { it.problem == Problem.OFFLINE }
            assertEquals(2, library.shared())
        }
        received.clear()
        val done = MockResponse.Builder().code(204).build()
        answer = { if (it.containsKey("target")) done else MockResponse.Builder().body("{}").build() }
        test { library ->
            assertEquals(2, library.shared())
            library.sent()
        }
        // The first may have been on its way once more when the first process ended.
        assertEquals(listOf(null, "shared"), received.map { it["target"]?.jsonPrimitive?.content }.distinct())
        assertEquals(
            setOf(id(1), id(2)),
            received
                .last()
                .getValue("assetIds")
                .jsonArray
                .map { it.jsonPrimitive.content }
                .toSet(),
        )
    }

    @Test
    fun `a move someone got ahead of is undone as a whole and says why`() =
        test { library ->
            library.refresh()
            answer = refusal(403, "move_forbidden")
            library.change(Change.SHARE, library.all())

            assertEquals("move_forbidden", library.refused.first().code)
            assertEquals(0, library.shared())
            assertEquals(1, received.size)
        }

    @Test
    fun `a hotel's sign-in page has not moved anything`() =
        test { library ->
            library.refresh()
            answer = { MockResponse.Builder().body("<html>").build() }
            library.change(Change.SHARE, library.all())
            library.status.first { it.problem == Problem.SERVER }
            assertEquals(1, library.status.value.waiting)
            assertEquals(2, library.shared())
        }

    @Test
    fun `a move that cannot be is not even queued`() =
        test { library ->
            assets = listOf(asset(1, library = SHARED), asset(2, library = SHARED, contributor = BEN))
            library.refresh()

            assertFalse(library.change(Change.UNSHARE, library.all()))

            assertEquals("move_forbidden", library.refused.first().code)
            assertEquals(2, library.shared())
            assertEquals(0, library.status.value.waiting)
        }

    @Test
    fun `an album made offline reaches the server in order, and what it refuses is left out`() {
        val made = AlbumChange.Create("Summer")
        test { library ->
            library.refresh()
            answer = { MockResponse.Builder().onResponseStart(SocketEffect.CloseSocket()).build() }
            assertTrue(library.change(listOf(made, AlbumChange.Add(made.album, library.all()))))
            library.status.first { it.problem == Problem.OFFLINE }
            assertEquals(listOf("Summer" to 2), library.albums().first().map { it.name to it.count })
            library.change(listOf(AlbumChange.Rename(made.album, "Lisbon")))
        }
        val trashed = refusal(409, "asset_trashed")
        answer = { change ->
            val assets = change.getValue("command").jsonObject["assetIds"]?.jsonArray
            if (assets?.size == 2) trashed(change) else MockResponse.Builder().body("{}").build()
        }
        test { library ->
            assertEquals(LeftOut("Lisbon", 1), library.refused.first().leftOut)
            library.sent()
            assertEquals(listOf("Lisbon" to 1), library.albums().first().map { it.name to it.count })
        }
        // The first process sent the album in vain, how often is a matter of time.
        val sent = received.distinct()
        assertEquals(
            listOf("createAlbum", "addToAlbum", "addToAlbum", "renameAlbum"),
            sent.map {
                it
                    .getValue("command")
                    .jsonObject
                    .getValue("type")
                    .jsonPrimitive.content
            },
        )
        assertEquals("the same change, without what was refused", sent[1]["id"], sent[2]["id"])
    }

    @Test
    fun `a page that closes does not take its change along`() =
        test { library ->
            library.refresh()
            // Once the server has it, the next sync takes the album away: this server never lists it.
            answer = refusal(503, "unavailable")
            val page = launch(start = CoroutineStart.UNDISPATCHED) { library.change(listOf(AlbumChange.Create("A"))) }
            page.cancel()
            library.albums().first { it.isNotEmpty() }
        }

    @Test
    fun `a device that was signed out keeps its changes for later`() {
        answer = refusal(401, "unauthenticated")
        test { library ->
            library.refresh()
            library.change(Change.FAVOURITE, library.all())
            library.status.first { it.signedOut }
            assertEquals(2, library.favourites())
            library.change(Change.ARCHIVE, library.all().copyOf(1))
            assertEquals(2, library.status.value.waiting)
            assertEquals(1, received.size)
        }
        answer = { MockResponse.Builder().body("{}").build() }
        test { it.sent() }
    }

    @Test
    fun `tells what waits from what is refused`() {
        fun refused(
            status: Int,
            code: String = "x",
        ) = ApiException.Refused(status, code, emptyList(), null, "")
        assertTrue(ApiException.Unreachable(IOException()).passes())
        assertTrue(ApiException.Unexpected(502).passes())
        assertTrue(refused(500).passes())
        assertTrue(refused(429).passes())
        assertTrue(refused(401, "unauthenticated").passes())
        assertTrue(refused(409, "photos_changed").passes())
        assertFalse(refused(403, "delete_forbidden").passes())
        assertFalse(refused(404, "assets_not_found").passes())
        assertFalse(refused(409, "command_conflict").passes())
    }
}
