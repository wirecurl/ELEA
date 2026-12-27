package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.core.Area
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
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
            Library.open(folder.root, cache, ME, api, WritingPainter).use { withTimeout(20.seconds) { block(it) } }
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
    fun `a face whose photo is hidden while its picture arrives leaves none`() =
        test { library ->
            library.sync(withFaces)
            val face = library.faceIn(1)
            val photo = library.timeline(TimelineView.LIBRARY).first().key(1)
            answers = { request ->
                if (request.url.encodedPath.startsWith("/api/faces")) {
                    runBlocking { library.hide(longArrayOf(photo)) }
                    image("face")
                } else {
                    refusal(503, "unavailable")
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

    private val commands = CopyOnWriteArrayList<JsonObject>()

    /** Takes commands as a server does; [refused] answers those it does not take. */
    private fun takeCommands(refused: (JsonObject) -> MockResponse? = { null }) {
        answers = { request ->
            if (request.url.encodedPath == "/api/commands") {
                val request = Json.parseToJsonElement(request.body?.utf8().orEmpty()).jsonObject
                commands += request
                refused(request.getValue("command").jsonObject) ?: answer("{}")
            } else {
                refusal(404, "not_found")
            }
        }
    }

    private fun types() =
        commands.map {
            it
                .getValue("command")
                .jsonObject
                .getValue("type")
                .jsonPrimitive.content
        }

    private suspend fun Library.nameOf(person: Int) = person(id(person)).first()?.person?.name

    @Test
    fun `what is said offline waits and goes out in order once the server is back`() =
        test { library ->
            library.sync(withFaces)
            answers = { refusal(503, "unavailable") }
            val unknown = library.faceIn(0)
            val eve = PersonChange.Create(Faces.Of(longArrayOf(unknown.key)), "Eve")
            assertNotNull(library.change(eve))
            assertNotNull(library.change(PersonChange.Rename(id(20), "Ida")))
            val undo = checkNotNull(library.change(PersonChange.Hide(eve.person, hidden = true)))
            library.undo(undo)
            assertNull("nothing to change", library.change(PersonChange.Rename(id(20), "Ida")))
            assertEquals(4, library.status.value.waiting)
            assertEquals("Ida", library.nameOf(20))
            assertEquals(
                1,
                library.timeline(TimelineView.LIBRARY, subject = Subject(people = listOf(eve.person))).first().size,
            )

            takeCommands()
            sync = { page(people = listOf(person(20, name = "Ida"))) }
            library.refresh()
            library.status.first { it.waiting == 0 }
            assertEquals(listOf("createPerson", "renamePerson", "setPersonHidden", "setPersonHidden"), types())
            assertEquals(4, commands.map { it.getValue("id") }.toSet().size)
        }

    @Test
    fun `a refused change is told and what the server has shows again`() =
        test { library ->
            library.sync(withFaces)
            takeCommands { refusal(404, "person_not_found") }
            library.change(PersonChange.Rename(id(20), "Ida"))
            assertEquals("person_not_found", library.refused.first().code)
            assertEquals("Ada", library.nameOf(20))
        }

    @Test
    fun `making two people one waits for what was said before, and can be undone`() =
        test { library ->
            library.sync(withFaces)
            takeCommands()
            library.change(PersonChange.Rename(id(20), "Ida"))
            sync = { page(tombstones = listOf(gone("person", id(20)))) }
            val undo = library.merge(kept = id(21), others = listOf(id(20)))
            assertEquals(listOf("renamePerson", "mergePeople"), types())
            assertEquals(
                """{"type":"mergePeople","personId":"${id(21)}","otherIds":["${id(20)}"]}""",
                commands.last().getValue("command").toString(),
            )
            assertNull("the answer brought what came of it", library.person(id(20)).first())

            library.undo(undo)
            library.status.first { it.waiting == 0 }
            val merge = commands[1].getValue("id")
            assertEquals(
                """{"type":"undoPeopleEdit","commandId":$merge}""",
                commands.last().getValue("command").toString(),
            )
        }

    @Test
    fun `making two people one needs the server`() =
        test { library ->
            library.sync(withFaces)
            takeCommands { refusal(409, "another_library") }
            val refused =
                assertThrows(ApiException.Refused::class.java) {
                    runBlocking { library.merge(id(20), listOf(id(21))) }
                }
            assertEquals("another_library", refused.code)

            server.close()
            assertThrows(ApiException.Unreachable::class.java) { runBlocking { library.keepApart(id(20), id(21)) } }
            library.change(PersonChange.Rename(id(20), "Ida"))
            assertThrows(ApiException.Unreachable::class.java) { runBlocking { library.merge(id(20), listOf(id(21))) } }
            assertEquals("what can wait does", 1, library.status.value.waiting)
            assertEquals("Ida", library.nameOf(20))
        }

    @Test
    fun `suggestions leave out what is not here or was answered already`() =
        test { library ->
            library.sync(
                page(
                    libraries = listOf(library()),
                    assets = (1..4).map { asset(it) },
                    people = listOf(person(20, name = "Ada"), person(21), person(22, name = "Cy", hidden = true)),
                    faces =
                        listOf(face(30, asset = 1, person = 20), face(34, asset = 4, person = 21)) +
                            (1..3).map { face(30 + it, asset = it) },
                ),
            )
            answers = { request ->
                if (request.url.encodedPath == "/api/people/suggestions") {
                    answer(
                        """
                        {"people":[],"alike":[{"personId":"${id(20)}","otherId":"${id(21)}"},
                          {"personId":"${id(20)}","otherId":"${id(22)}"},{"personId":"${id(29)}","otherId":"${id(20)}"}],
                         "faces":[{"personId":"${id(20)}","count":9,"faces":[${listOf(33, 31, 32, 39).joinToString {
                            """{"id":"${id(it)}","assetId":"${id(1)}"}"""
                        }}]},{"personId":"${id(22)}","count":1,"faces":[{"id":"${id(33)}","assetId":"${id(3)}"}]}]}
                        """,
                    )
                } else {
                    refusal(503, "unavailable")
                }
            }
            val first = library.suggestions(Scope.ALL)
            assertEquals(listOf(id(20) to id(21)), first.alike.map { (one, other) -> one.person.id to other.person.id })
            val asked = first.faces.single()
            assertEquals("Ada", asked.person.person.name)
            assertEquals(3 to 8, asked.faces.size to asked.count)

            library.change(PersonChange.Reject(id(20), Faces.Of(longArrayOf(asked.faces[0].key))))
            library.change(PersonChange.Assign(id(20), Faces.Of(longArrayOf(asked.faces[1].key))))
            assertEquals(
                asked.faces.drop(2),
                library
                    .suggestions(Scope.ALL)
                    .faces
                    .single()
                    .faces,
            )
        }

    @Test
    fun `a marked face is cut out here until the server has heard of it`() =
        test { library ->
            library.sync(withFaces)
            val photo = library.timeline(TimelineView.LIBRARY).first().key(0)
            val place = Area(0.6, 0.6, 0.2, 0.2)
            answers = { refusal(503, "unavailable") }
            val undo = library.change(FaceChange.Add(photo, place, geometry = null, Whose.New("Eve")))
            assertNotNull(undo)
            val marked =
                library
                    .faces(photo)
                    .first()
                    .single { it.isDrawnHere }
            assertEquals(CutOut(photo, place), library.cutOut(marked.face.key))
            sync = {
                page(faces = listOf(face(33, asset = 2, left = 0.6, top = 0.6).replace(id(33), marked.id)))
            }

            answers = { request ->
                if (request.url.encodedPath == "/api/commands") answer("{}") else image("face")
            }
            library.refresh()
            library.status.first { it.waiting == 0 }
            assertNull(library.cutOut(marked.face.key))
            assertEquals("face", library.faceImage(marked.face.key)?.readText())
        }

    @Test
    fun `a frame around a face that is there is refused without asking the server`() =
        test { library ->
            library.sync(withFaces)
            val photo = library.timeline(TimelineView.LIBRARY).first().key(0)
            val place =
                checkNotNull(
                    library
                        .faces(photo)
                        .first()
                        .single()
                        .place,
                )
            assertNull(library.change(FaceChange.Add(photo, place, geometry = null, whose = null)))
            assertEquals("place_taken", library.refused.first().code)
            assertEquals(0, library.status.value.waiting)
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
