package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.core.Area
import elea.core.Mask
import elea.core.PhotoEdit
import elea.core.PhotoPerson
import elea.core.PhotoPersons
import elea.core.Subject
import elea.core.SubjectKind
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.JsonPrimitive
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import okio.ByteString.Companion.encodeUtf8
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.seconds

/** The maps of subjects: how the phone gets them, keeps them for edits and draws with them. */
class SubjectMapsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = MockWebServer()
    private val answers = ConcurrentHashMap<String, Pair<Int, String>>()
    private val asked = CopyOnWriteArrayList<String>()

    @Volatile
    private var assets = listOf(photo(1))

    @Volatile
    private var tombstones = emptyList<String>()

    private val map = "a cat".encodeUtf8()
    private val name = map.sha256().hex()
    private val path = "/api/assets/${id(1)}/subject"
    private val masks = listOf(Mask(subject = Subject(name), adjustments = mapOf("exposure" to 1.0)))

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val asks = "${request.method} ${request.url.encodedPath}"
                    if (asks == "GET /api/sync") {
                        val page = page(assets, listOf(library()), tombstones = tombstones)
                        return MockResponse.Builder().body(page).build()
                    }
                    if ("/subject" in asks) {
                        asked += asks +
                            request.url.encodedQuery
                                ?.let { "?$it" }
                                .orEmpty()
                    }
                    val (status, body) = answers[asks] ?: (404 to """{"error":"map_not_found","message":""}""")
                    return MockResponse
                        .Builder()
                        .code(status)
                        .body(body)
                        .apply { if (asks.endsWith("/preview")) addHeader("Content-Type", "image/jpeg") }
                        .apply { if (request.method == "POST") headersDelay(200, TimeUnit.MILLISECONDS) }
                        .build()
                }
            }
        server.startOnLoopback()
        answers["GET $path/$name"] = 200 to map.utf8()
        answers["GET /api/assets/${id(1)}/preview"] = 200 to "shown"
        answers["GET /api/assets/${id(1)}/unedited/preview"] = 200 to "file"
    }

    @After
    fun stop() = server.close()

    private fun photo(
        number: Int,
        settings: String? = null,
        versions: List<String> = emptyList(),
    ) = asset(
        number,
        size = 400 to 300,
        edit = settings?.let { edit(rendering = 0x900, settings = it) },
        versions = versions,
        resources =
            listOfNotNull(
                resource(number + 0x1000, pixels = 400 to 300),
                settings?.let { resource(0x900, "fullSizePhoto", pixels = 400 to 300) },
            ),
    )

    private fun test(block: suspend (Library) -> Unit) =
        runBlocking {
            val http = OkHttpClient.Builder().readTimeout(100, TimeUnit.MILLISECONDS).build()
            val api = ApiClient(http, server.url("/"), "secret")
            Library.open(folder.root, folder.root.resolve("cache"), ME, api, WritingPainter).use {
                withTimeout(20.seconds) {
                    it.refresh()
                    block(it)
                }
            }
        }

    private suspend fun Library.key(index: Int = 0) = timeline(TimelineView.LIBRARY).first().key(index)

    private suspend fun Library.preview() = image(key(), Rendition.PREVIEW, fetch = false)?.readText()

    private fun <T> database(use: (Database) -> T): T =
        Database(folder.root.resolve("libraries/$ME/library.sqlite")).use(use)

    /** The maps left once those nothing needs were cleared away. */
    private fun kept(): List<String> =
        database { store ->
            store.write(::dropMaps)
            store.look {
                it.query("SELECT CAST(content AS TEXT) FROM subject_maps ORDER BY 1") { row -> row.getText(0) }
            }
        }

    @Test
    fun `the server is given the time it takes to find a subject`() =
        test { library ->
            answers["POST $path"] = 200 to """{"map":"$name"}"""
            assertEquals(name, library.subjectMaps.find(library.key()))
            answers["POST $path"] = 200 to """{"map":null}"""
            assertNull("which not every photo has", library.subjectMaps.find(library.key()))
            answers["POST $path"] = 409 to """{"error":"model_not_ready","message":""}"""
            val refusal =
                assertThrows(ApiException.Refused::class.java) {
                    runBlocking { library.subjectMaps.find(library.key()) }
                }
            assertEquals("model_not_ready", refusal.code)
            assertThrows(ApiException.Refused::class.java) { runBlocking { library.subjectMaps.find(4711) } }
            assertEquals("a photo that is gone is not asked about", List(3) { "POST $path" }, asked)
        }

    @Test
    fun `only the sky is asked for by its kind, which an older server does not know`() =
        test { library ->
            answers["POST $path"] = 200 to """{"map":"$name"}"""
            for (kind in listOf(SubjectKind.SUBJECT, SubjectKind.SKY)) {
                assertEquals(name, library.subjectMaps.find(library.key(), kind))
            }
            assertEquals(listOf("POST $path", "POST $path?kind=sky"), asked)
        }

    @Test
    fun `persons are asked for all at once and come as the server orders them`() =
        test { library ->
            val asks = "POST /api/assets/${id(1)}/persons"
            val frame = """"left":0.5,"top":0.25,"width":0.25,"height":0.75"""
            answers[asks] = 200 to """{"persons":[{"map":"$name",$frame},{"map":"${"0a".repeat(32)}",$frame}]}"""
            val (first, second) = listOf(name, "0a".repeat(32)).map { PhotoPerson(it, 0.5, 0.25, 0.25, 0.75) }
            val several = PhotoPersons(listOf(first, second))
            assertEquals("an older server", several, library.subjectMaps.findPersons(library.key()))
            val everyone = "0b".repeat(32)
            answers[asks] =
                200 to """{"persons":[{"map":"$name",$frame},{"map":"${second.map}",$frame}],"everyone":"$everyone"}"""
            assertEquals(several.copy(everyone = everyone), library.subjectMaps.findPersons(library.key()))
            answers[asks] = 200 to """{"persons":[],"everyone":null}"""
            assertEquals(PhotoPersons(emptyList()), library.subjectMaps.findPersons(library.key()))
            answers[asks] = 409 to """{"error":"subjects_disabled","message":""}"""
            assertThrows(ApiException.Refused::class.java) {
                runBlocking { library.subjectMaps.findPersons(library.key()) }
            }
            assertThrows(ApiException.Refused::class.java) { runBlocking { library.subjectMaps.findPersons(4711) } }
        }

    @Test
    fun `a map is fetched once, and only as what its name says`() =
        test { library ->
            val key = library.key()
            assertNull(library.subjectMaps.map(key, name, fetch = false))
            answers["GET $path/$name"] = 200 to "a c"
            assertNull("it came in part", library.subjectMaps.map(key, name))
            answers["GET $path/$name"] = 200 to map.utf8()
            assertArrayEquals(map.toByteArray(), library.subjectMaps.map(key, name))
            answers.clear()
            assertArrayEquals(map.toByteArray(), library.subjectMaps.map(key, name))
            assertNull(library.subjectMaps.map(key, "0b".repeat(32)))
            assertNull("which would be another address", library.subjectMaps.map(key, "../../assets"))
            assertEquals(List(2) { "GET $path/$name" } + "GET $path/${"0b".repeat(32)}", asked)
        }

    @Test
    fun `an edit keeps its map, and is drawn with it once the server is gone`() {
        test { library ->
            library.image(library.key(), Rendition.PREVIEW)
            answers.clear()
            library
                .edit(
                    EditChange.Set(PhotoEdit(quarterTurns = 1), "{}", masks, maps = listOf(map)),
                    longArrayOf(library.key()),
                )
            assertEquals("shown by 1 within 1.0 at 2048 in {} around a cat for 400 pixels", library.preview())
            assertEquals("nobody has to ask for it", emptyList<String>(), asked)
        }
        assertEquals("while it waits", listOf("a cat"), kept())
    }

    @Test
    fun `without its map a photo shows what the server has, never itself without the mask`() =
        test { library ->
            library.image(library.key(), Rendition.PREVIEW)
            library.edit(EditChange.Set(PhotoEdit(quarterTurns = 1), "{}", masks), longArrayOf(library.key()))
            val asset = checkNotNull(library.asset(library.key()).first())
            assertFalse(asset.isRedrawn)
            assertEquals(400 to 300, asset.width to asset.height)
            assertEquals("shown", library.preview())
            assertEquals(
                "though it knows the edit",
                listOf(true, masks),
                asset.edit?.run { listOf(isKnown, this.masks) },
            )
        }

    @Test
    fun `an edit with two maps is drawn with both of them, and not with one`() {
        val sky = "a sky".encodeUtf8()
        val both = masks + Mask(subject = Subject(sky.sha256().hex(), SubjectKind.SKY))
        val turned = PhotoEdit(quarterTurns = 1)
        test { library ->
            library.image(library.key(), Rendition.PREVIEW)
            library.edit(EditChange.Set(PhotoEdit.NONE, "{}", both, maps = listOf(map)), longArrayOf(library.key()))
            assertEquals("shown", library.preview())
            library.edit(EditChange.Set(turned, "{}", both, maps = listOf(map, sky)), longArrayOf(library.key()))
            val drawn = "shown by 1 within 1.0 at 2048 in {} around a cat around a sky for 400 pixels"
            assertEquals(drawn, library.preview())
            val state = PhotoState(turned, "{}", both)
            assertEquals(
                "a cat around a sky for 400 pixels",
                library.drawnAs(library.key(), state, fetch = false)?.decodeToString()?.substringAfter(" around "),
            )
        }
        assertEquals("while it waits", listOf("a cat", "a sky"), kept())
    }

    @Test
    fun `turning or cutting what the server drew takes no map`() {
        val settings = settings(more = masksOf(name))
        assets = listOf(photo(1, settings))
        test { library ->
            library.image(library.key(), Rendition.PREVIEW)
            library.edit(EditChange.Turn(1), longArrayOf(library.key()))
            assertEquals("shown by 1 within 1.0 at 2048", library.preview())
            val edit = checkNotNull(library.asset(library.key()).first()?.edit)
            val half = PhotoEdit(crop = Area(0.0, 0.0, 0.5, 1.0))
            library.edit(EditChange.Set(half, edit.colour, edit.masks), longArrayOf(library.key()))
            assertEquals("shown by 0 within 0.5 at 2048", library.preview())
        }
    }

    @Test
    fun `a state is drawn with its map, which is fetched, or not at all`() =
        test { library ->
            val state = PhotoState(PhotoEdit.NONE, "{}", masks)
            assertNull(library.drawnAs(library.key(), state, fetch = false))
            answers.remove("GET $path/$name")
            assertNull("nobody has it", library.drawnAs(library.key(), state))
            answers["GET $path/$name"] = 200 to map.utf8()
            val drawn = library.drawnAs(library.key(), state)?.decodeToString()
            assertEquals("a cat for 400 pixels", drawn?.substringAfter(" around "))
        }

    @Test
    fun `maps stay as long as an edit, a waiting change or a version needs them`() {
        val names = listOf("edit", "version", "change", "naming", "nothing", "hidden")
        val hashes = names.associateWith { it.encodeUtf8().sha256().hex() }

        fun of(name: String) = settings(more = masksOf(hashes.getValue(name)))
        assets =
            listOf(
                photo(1, of("edit"), versions = listOf(version("a", of("version")))),
                photo(2),
                photo(3, of("hidden")),
            )
        test {}
        database { store ->
            store.write {
                hashes.forEach { (name, hash) -> keepMap(it, hash, name.toByteArray()) }
                it.run("INSERT INTO changes (id, command_id, field, value) VALUES (7, 'c7', 'photo_edit', 1)")
                it.run("INSERT INTO change_edits (asset_id, change_id, settings) VALUES (?, 7, ?)", id(2), of("change"))
                val keep = """{"type":"keep","name":"c","settings":${JsonPrimitive(of("naming"))}}"""
                val namings = """[{"type":"drop","name":"b"},$keep]"""
                it.run("INSERT INTO change_versions VALUES (7, ?, ?)", id(2), namings)
                it.run("UPDATE assets SET trashed = $AS_HIDDEN WHERE id = ?", id(3))
            }
        }
        assertEquals(listOf("change", "edit", "naming", "version"), kept())
    }

    @Test
    fun `the map goes with its photo at once`() {
        assets = listOf(photo(1, settings(more = masksOf(name))))
        test { library ->
            val key = library.key()
            library.subjectMaps.map(key, name)
            library.refresh()
            assertTrue(library.subjectMaps.map(key, name, fetch = false) != null)
            assets = emptyList()
            tombstones = listOf("""{"kind":"asset","id":"${id(1)}"}""")
            library.refresh()
            assertNull(library.subjectMaps.map(key, name, fetch = false))
        }
    }

    @Test
    fun `what nothing needs any more is cleared away when the app starts`() {
        test { library -> library.subjectMaps.map(library.key(), name) }
        test { library -> while (library.subjectMaps.map(library.key(), name, fetch = false) != null) delay(5) }
    }

    @Test
    fun `what the server says of finding subjects is there without it, too`() {
        fun says(more: String) {
            answers["GET /api/server"] = 200 to """{"version":"0","needsSetup":false,"passkeys":false$more}"""
        }
        says(""","subjects":true""")
        test { library ->
            assertEquals(0, library.serverFinding.level.value)
            library.serverFinding.refresh()
            assertEquals(FINDS_SUBJECTS, library.serverFinding.level.value)
            says(""","subjects":true,"sky":true""")
            library.serverFinding.refresh()
        }
        test { assertEquals(FINDS_SKY, it.serverFinding.level.value) }
        says(""","subjects":true,"sky":true,"persons":true""")
        test { library ->
            library.serverFinding.refresh()
            assertEquals(FINDS_PERSONS, library.serverFinding.level.value)
        }
        says("")
        test { library ->
            library.serverFinding.refresh()
            assertEquals("an older one", 0, library.serverFinding.level.value)
        }
    }
}
