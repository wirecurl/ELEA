package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import mockwebserver3.SocketEffect
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds

/** How a store from before collections comes to know of each photo where it belongs, whatever the server and the net do. */
class LibraryCollectionsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }
    private val server = MockWebServer()

    /** The cursors asked for, in order; null for a sync from the start. */
    private val asked = CopyOnWriteArrayList<String?>()

    /** How often the server was asked whether it knows collections. */
    private val probes = CopyOnWriteArrayList<String>()

    @Volatile
    private var sync: (String?) -> MockResponse = { answer(page()) }

    @Volatile
    private var collections: () -> MockResponse = { answer("[]") }

    @Volatile
    private var progress: () -> MockResponse = { refusal(404, "not_found") }

    @Volatile
    private var commands: () -> MockResponse = { refusal(503, "unavailable") }

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse =
                    when (request.url.encodedPath) {
                        "/api/sync" -> {
                            val cursor = request.url.queryParameter("after")
                            asked += cursor
                            sync(cursor)
                        }

                        "/api/collections" -> {
                            probes += request.url.query.orEmpty()
                            collections()
                        }

                        "/api/collections/progress" -> {
                            probes += "progress of " + request.url.queryParameter("scope")
                            progress()
                        }

                        "/api/commands" -> {
                            commands()
                        }

                        else -> {
                            refusal(404, "not_found")
                        }
                    }
            }
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun answer(body: String) = MockResponse.Builder().body(body).build()

    private fun refusal(
        status: Int,
        code: String,
    ) = MockResponse
        .Builder()
        .code(status)
        .body("""{"error":"$code","message":""}""")
        .build()

    private fun test(block: suspend (Library) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, cache, ME, api, WritingPainter).use { withTimeout(20.seconds) { block(it) } }
        }

    private val before = (1..3).map { asset(it, takenByContributor = null) }
    private val after = (1..3).map { asset(it, traits = if (it == 2) setOf("selfie") else emptySet()) }

    /** Leaves a store that a server from before collections filled, with three photos and perhaps a change that [waits]. */
    private fun leaveAsBefore(waits: Boolean = false) {
        val directory = folder.root.resolve("libraries/$ME").apply { mkdirs() }
        Database(directory.resolve("library.sqlite")).use { old ->
            old.write { store ->
                store.run("INSERT INTO libraries (id, kind, generation) VALUES (?, 'personal', 0)", PERSONAL)
                store.run("INSERT INTO library_members VALUES (?, 0, ?)", PERSONAL, ME)
                (1..3).forEach { number ->
                    store.run(
                        """
                        INSERT INTO assets (key, id, library_id, server_library_id, contributor_id, is_video, taken_at,
                            created_at, display, primary_resource_id, favourite, server_favourite, server_archived,
                            server_trashed, generation)
                        VALUES (?1, ?2, ?3, ?3, ?4, 0, 0, 0, 'processed', ?5, ?6, 0, 0, 0, 0)
                        """,
                        number,
                        id(number),
                        PERSONAL,
                        ME,
                        id(number + 0x1000),
                        waits && number == 1,
                    )
                }
                if (waits) {
                    store
                        .run("INSERT INTO changes (command_id, field, value, made_at) VALUES ('c1', 'favourite', 1, 9)")
                    store.run("INSERT INTO change_assets VALUES (?, 1)", id(1))
                }
                store.run("UPDATE sync_state SET cursor = 'end', complete = 1")
            }
        }
    }

    private suspend fun Library.gathered() = collections(Scope.ALL).first()

    private suspend fun Library.assertNothingLost() {
        val timeline = timeline(TimelineView.LIBRARY).first()
        assertEquals(3, timeline.size)
        assertTrue("the change is still on top", timeline.isFavourite(timeline.indexOf(1)))
        assertEquals(1, status.value.waiting)
        assertTrue(status.value.complete)
    }

    @Test
    fun `an update reads everything once more, goes on where it broke off, and then never again`() {
        leaveAsBefore(waits = true)
        test { library ->
            library.assertNothingLost()
            assertEquals("before any sync", Collections(null, complete = true, isTold = null), library.gathered())
            sync = { cursor ->
                when (cursor) {
                    "end" -> {
                        answer(page(cursor = "end"))
                    }

                    null -> {
                        answer(
                            page(assets = after.take(1), libraries = listOf(library()), cursor = "1", hasMore = true),
                        )
                    }

                    else -> {
                        refusal(500, "internal")
                    }
                }
            }
            library.refresh()
            assertEquals(Problem.SERVER, library.status.value.problem)
            library.assertNothingLost()
            assertEquals(Collections(null, complete = false, isTold = true), library.gathered())
        }
        test { library ->
            assertEquals("after a restart", Collections(null, complete = false, isTold = true), library.gathered())
            sync = { cursor ->
                when (cursor) {
                    "1" -> answer(page(assets = after.drop(1), cursor = "2"))
                    else -> answer(page(cursor = "3"))
                }
            }
            repeat(3) { library.refresh() }
            library.assertNothingLost()
            val gathered = library.gathered()
            assertEquals(true to true, gathered.complete to gathered.isTold)
            val expected = listOf(PhotoCollection.TAKEN_BY_ME to 3, PhotoCollection.SELFIES to 1)
            assertEquals(expected, gathered.all?.map { it.collection to it.count })
        }
        assertEquals(listOf("end", null, "1", "1", "2", "3"), asked)
        assertEquals("asked once", listOf("scope=all"), probes)
    }

    @Test
    fun `a server without collections is not read again until it knows them`() {
        leaveAsBefore()
        collections = { refusal(404, "not_found") }
        sync = { answer(page(assets = before.take(1), cursor = "end")) }
        test { library ->
            repeat(3) { library.refresh() }
            assertNull(library.status.value.problem)
            assertEquals(3, library.timeline(TimelineView.LIBRARY).first().size)
            assertEquals(Collections(null, complete = true, isTold = false), library.gathered())
            assertEquals(false, library.knowsCollections.first())
            assertEquals(listOf("end", "end", "end"), asked)

            // Brought up to date, it says nothing new of photos on its own.
            asked.clear()
            collections = { answer("[]") }
            sync = { cursor ->
                val all = if (cursor == null) after else emptyList()
                answer(page(assets = all, libraries = listOf(library()), cursor = "new"))
            }
            repeat(3) { library.refresh() }
            assertEquals(listOf("end", null, "new", "new"), asked)
            assertEquals(true, library.gathered().isTold)
            assertEquals(2, library.gathered().all?.size)
            assertEquals(true, library.knowsCollections.first())
        }
    }

    @Test
    fun `a first sync that an old server began is made up for`() {
        collections = { refusal(404, "not_found") }
        sync = { cursor ->
            if (cursor == null) {
                answer(page(assets = before.take(1), libraries = listOf(library()), cursor = "1", hasMore = true))
            } else {
                refusal(500, "internal")
            }
        }
        test { library ->
            library.refresh()
            assertEquals("the first sync comes first", emptyList<String>(), probes)
            collections = { answer("[]") }
            sync = { cursor -> answer(page(assets = if (cursor == null) after else after.drop(1), cursor = "end")) }
            library.refresh()
            assertEquals(listOf(null, "1", "1", null), asked)
            assertTrue(library.knowsCollections.first())
        }
    }

    @Test
    fun `an answer that says nothing leaves the question open, and the sync is no failure for it`() {
        leaveAsBefore()
        sync = { answer(page(cursor = "end")) }
        test { library ->
            val answers =
                listOf(
                    refusal(503, "unavailable"),
                    refusal(429, "too_many_requests"),
                    answer("<html>Sign in to the Wi-Fi</html>"),
                )
            answers.forEach { said ->
                collections = { said }
                library.refresh()
                assertNull(library.status.value.problem)
                assertEquals(Collections(null, complete = true, isTold = null), library.gathered())
            }
            assertEquals(listOf("end", "end", "end"), asked)

            collections = { MockResponse.Builder().onResponseStart(SocketEffect.CloseSocket()).build() }
            library.refresh()
            assertEquals(Problem.OFFLINE, library.status.value.problem)
        }
    }

    @Test
    fun `an empty library is not asked about`() =
        test { library ->
            collections = { refusal(404, "not_found") }
            library.refresh()
            assertEquals(emptyList<String>(), probes)
            assertEquals(Collections(emptyList(), complete = true, isTold = null), library.gathered())
        }

    @Test
    fun `what was gathered last comes first when the list is opened again`() =
        test { library ->
            sync = { answer(page(assets = after, libraries = listOf(library()))) }
            library.refresh()
            assertEquals(2, library.gathered().all?.size)
            sync = { answer(page(assets = listOf(asset(4, kind = "video")))) }
            library.refresh()
            assertEquals("as it was", 2, library.gathered().all?.size)
            assertEquals(
                3,
                library
                    .collections(Scope.ALL)
                    .first { it.all?.size != 2 }
                    .all
                    ?.size,
            )
            assertEquals(
                "of each scope",
                0,
                library
                    .collections(Scope.SHARED)
                    .first()
                    .all
                    ?.size,
            )
        }

    @Test
    fun `the server says how far recognising photos is, unless it does not do that`() =
        test { library ->
            assertNull(library.recognition(Scope.ALL))
            progress = {
                answer(
                    """
                    {"contents":{"state":"off","photos":{"read":2,"total":5}},
                     "qrCodes":{"state":"complete","photos":{"read":5,"total":5}},"later":1}
                    """,
                )
            }
            val recognition = checkNotNull(library.recognition(Scope.SHARED))
            val contents = Looked(RecognitionState.OFF, Looked.Photos(2, 5))
            assertEquals(contents, recognition.of(PhotoCollection.RECEIPTS))
            assertTrue(contents.isUnfinished)
            assertEquals(false, recognition.of(PhotoCollection.QR_CODES)?.isUnfinished)
            assertNull("goes by the files", recognition.of(PhotoCollection.SCREENSHOTS))
            assertEquals(listOf("progress of all", "progress of shared"), probes)

            progress = { refusal(500, "internal") }
            assertThrows(ApiException.Refused::class.java) { runBlocking { library.recognition(Scope.ALL) } }
        }

    @Test
    fun `what a user says of a photo reaches the server, and is known to be possible`() =
        test { library ->
            assertEquals(false, library.recognises.first())
            sync = { answer(page(listOf(asset(1, traits = setOf("receipt"))), listOf(library()))) }
            library.refresh()
            assertEquals(true, library.recognises.first())
            val key = library.timeline(TimelineView.LIBRARY).first().key(0)
            val undo = checkNotNull(library.deny(PhotoContent.RECEIPT, longArrayOf(key)))
            assertEquals(1, library.status.value.waiting)
            assertEquals(emptySet<PhotoContent>(), library.asset(key).first()?.contents)
            assertTrue(library.undo(undo))
            assertEquals(setOf(PhotoContent.RECEIPT), library.asset(key).first()?.contents)
            assertNull("changes nothing", library.recognise(key, setOf(PhotoContent.RECEIPT)))
        }
}
