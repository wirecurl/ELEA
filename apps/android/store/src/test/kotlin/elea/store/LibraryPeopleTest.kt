package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds

/** People of a library and the server they come from. */
class LibraryPeopleTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }
    private val server = MockWebServer()

    @Volatile
    private var sync: () -> String = { page() }

    /** Answers anything but a sync, by its path. */
    @Volatile
    private var answers: (RecordedRequest) -> MockResponse = { refusal(404, "not_found") }

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse =
                    if (request.url.encodedPath == "/api/sync") answer(sync()) else answers(request)
            }
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun answer(body: String) = MockResponse.Builder().body(body).build()

    private fun image(content: String) = answer(content).newBuilder().addHeader("Content-Type", "image/jpeg").build()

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
            Library.open(folder.root, cache, ME, api).use { withTimeout(20.seconds) { block(it) } }
        }

    private suspend fun Library.sync(page: String) {
        sync = { page }
        refresh()
        sync = { page() }
    }

    private val withFaces =
        page(
            libraries = listOf(library()),
            assets = listOf(asset(1), asset(2)),
            people = listOf(person(20, name = "Ada")),
            faces = listOf(face(30, asset = 1, person = 20), face(31, asset = 2)),
        )

    private suspend fun Library.faceIn(index: Int): Face {
        val key = timeline(TimelineView.LIBRARY).first().key(index)
        return faces(key).first().single().face
    }

    private fun pictures() =
        cache
            .walk()
            .filter { it.isFile }
            .map { it.name.substringBefore('.') }
            .toSet()

    @Test
    fun `the picture of a face is fetched once and goes with the face`() =
        test { library ->
            library.sync(withFaces)
            // The newest first, and the greater id of those of one time.
            val (known, unknown) = listOf(library.faceIn(1), library.faceIn(0))
            assertNull("the server has not made it", library.faceImage(known.key))

            val paths = CopyOnWriteArrayList<String>()
            answers = { request -> image("face").also { paths += request.url.encodedPath } }
            assertNull(library.faceImage(known.key, fetch = false))
            repeat(2) { assertEquals("face", library.faceImage(known.key)?.readText()) }
            library.faceImage(unknown.key)
            assertEquals(listOf(30, 31).map { "/api/faces/${id(it)}/thumbnail" }, paths)
            assertEquals(setOf(id(30), id(31)), pictures())

            library.sync(page(tombstones = listOf(gone("face", id(30)))))
            assertEquals(setOf(id(31)), pictures())
            assertNull(library.faceImage(known.key))
            library.sync(page(tombstones = listOf(gone("libraryFaces", PERSONAL))))
            assertEquals(emptySet<String>(), pictures())
        }

    @Test
    fun `a face that is deleted while its picture arrives leaves none`() =
        test { library ->
            library.sync(withFaces)
            val face = library.faceIn(1)
            answers = { request ->
                if (request.url.encodedPath.startsWith("/api/faces")) {
                    runBlocking { library.sync(page(tombstones = listOf(gone("asset", id(1))))) }
                    image("face")
                } else {
                    refusal(404, "not_found")
                }
            }
            assertNull(library.faceImage(face.key))
            assertEquals(emptySet<String>(), pictures())
        }

    @Test
    fun `pictures that an earlier process left behind go when the library opens`() {
        test { library ->
            library.sync(withFaces)
            answers = { image("face") }
            library.faceImage(library.faceIn(1).key)
        }
        // As if the process had ended between the two.
        Database(folder.root.resolve("libraries/$ME/library.sqlite")).use {
            it.write { store -> store.run("DELETE FROM faces") }
        }
        assertEquals(1, pictures().size)
        test { while (pictures().isNotEmpty()) delay(10) }
    }

    @Test
    fun `signing out leaves no picture of a face`() {
        test { library ->
            library.sync(withFaces)
            answers = { image("face") }
            library.faceImage(library.faceIn(1).key)
        }
        assertEquals(setOf(id(30)), pictures())
        runBlocking { Library.deleteAllBut(folder.root, cache, userId = null) }
        assertEquals(emptySet<String>(), pictures())
        assertFalse(folder.root.resolve("libraries/$ME").exists())
    }

    @Test
    fun `people alone do not have a timeline read again`() =
        test { library ->
            library.sync(withFaces)
            coroutineScope {
                val timelines = Channel<Int>(Channel.UNLIMITED)
                val names = Channel<List<String?>>(Channel.UNLIMITED)
                val ofPerson = Channel<Int>(Channel.UNLIMITED)
                val subject = Subject(people = listOf(id(20)))
                val following =
                    listOf(
                        launch { library.timeline(TimelineView.LIBRARY).collect { timelines.send(it.size) } },
                        launch {
                            library.people(Scope.ALL).collect { all -> names.send(all.all.map { it.person.name }) }
                        },
                        launch {
                            library.timeline(TimelineView.LIBRARY, subject = subject).collect { ofPerson.send(it.size) }
                        },
                    )
                assertEquals(2, timelines.receive())
                assertEquals(1, ofPerson.receive())
                assertEquals(listOf("Ada"), names.receive())

                val another = listOf(face(31, asset = 2, person = 20))
                library.sync(page(people = listOf(person(20, name = "Bo")), faces = another))
                assertEquals(listOf("Bo"), names.receive())
                assertEquals(2, ofPerson.receive())

                library.sync(page(assets = listOf(asset(3))))
                assertEquals("only now", 3, timelines.receive())
                following.forEach { it.cancel() }
            }
        }

    @Test
    fun `asks the server whether it looks for faces`() =
        test { library ->
            library.sync(withFaces)
            assertNull(library.people(Scope.ALL).first().findsFaces)
            val scopes = CopyOnWriteArrayList<String?>()
            answers = { request ->
                scopes += request.url.queryParameter("scope")
                answer("""{"enabled":true,"people":[],"suggestionCount":3}""")
            }
            assertEquals(3, library.askAboutPeople(Scope.SHARED))
            assertEquals(listOf("shared"), scopes)
            assertEquals(true, library.people(Scope.ALL).first().findsFaces)

            answers = { refusal(404, "not_found") }
            assertEquals("a server without people", 0, library.askAboutPeople(Scope.ALL))
            assertEquals(false, library.people(Scope.ALL).first().findsFaces)

            server.close()
            assertThrows(ApiException.Unreachable::class.java) { runBlocking { library.askAboutPeople(Scope.ALL) } }
            assertFalse("what it said last still stands", library.people(Scope.ALL).first().findsFaces ?: true)
        }
}
