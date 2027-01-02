package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.core.Area
import elea.core.PhotoEdit
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import okio.ByteString.Companion.encodeUtf8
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
import java.io.File
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds

/** The versions of a photo between a phone and its server, whatever that knows and refuses. */
class LibraryVersionsTest {
    @get:Rule
    val folder = TemporaryFolder()

    @get:Rule
    val others = TemporaryFolder()

    private val server = MockWebServer()

    /** The level of editing the server tells. */
    @Volatile
    private var level = VERSIONS_SINCE

    @Volatile
    private var assets = listOf(asset(1, edit = edit()))

    /** What it answers to a command, each of which is kept without the settings in it. */
    @Volatile
    private var commands: (JsonObject) -> MockResponse = { answer("{}") }
    private val told = CopyOnWriteArrayList<String>()

    @Volatile
    private var files: (String) -> MockResponse = { refusal(404, "not_found") }

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse =
                    when (val path = request.url.encodedPath) {
                        "/api/sync" -> {
                            answer(page(libraries = listOf(library()), assets = assets))
                        }

                        "/api/server" -> {
                            answer(
                                """{"version":"1","needsSetup":false,"passkeys":true,"editing":$level}""",
                            )
                        }

                        "/api/commands" -> {
                            take(checkNotNull(request.body).utf8())
                        }

                        else -> {
                            files(path)
                        }
                    }
            }
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun take(body: String): MockResponse {
        val command =
            Json
                .parseToJsonElement(body)
                .jsonObject
                .getValue("command")
                .jsonObject
        told += JsonObject(command - setOf("edit", "assetId")).toString()
        return commands(command)
    }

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

    private fun test(block: suspend (Library) -> Unit) = runBlocking { start(folder.root, block) }

    private suspend fun start(
        files: File,
        block: suspend (Library) -> Unit,
    ) {
        val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
        Library.open(files, files.resolve("cache"), ME, api, WritingPainter).use {
            withTimeout(20.seconds) { block(it) }
        }
    }

    private suspend fun Library.key() = timeline(TimelineView.LIBRARY).first().key(0)

    private suspend fun Library.asset() = checkNotNull(asset(key()).first())

    private suspend fun Library.names() = asset().versions.map { it.name }

    private suspend fun Library.settle() = status.first { it.waiting == 0 }

    private val turned = PhotoEdit(quarterTurns = 2)

    @Test
    fun `versions are kept without a network, over the end of the app, and told once there is one`() {
        commands = { refusal(503, "unavailable") }
        test { library ->
            library.refresh()
            val names = VersionNames("a", earlier = "Version 1")
            library.edit(EditChange.Set(turned, "{}", keep = names), longArrayOf(library.key()))
            assertTrue(library.change(VersionChange.Rename("a", "b"), library.key()))
            assertEquals(
                listOf("b" to true, "Version 1" to false),
                library.asset().versions.map { it.name to it.isShown },
            )
        }
        told.clear()
        commands = { answer("{}") }
        test { library ->
            assertEquals(listOf("b", "Version 1"), library.names())
            library.settle()
            assertEquals(
                listOf(
                    """{"type":"setPhotoEdit","keep":{"name":"a","earlier":"Version 1"}}""",
                    """{"type":"renamePhotoVersion","from":"a","to":"b"}""",
                ),
                told.distinct(),
            )
        }
    }

    @Test
    fun `an edit that waited goes out at every start`() {
        commands = { refusal(503, "unavailable") }
        test { library ->
            library.refresh()
            library.edit(EditChange.Set(turned, "{}"), longArrayOf(library.key()))
        }
        commands = { answer("{}") }
        // Many at once, since what one needs to send was missing only now and then.
        val phones = List(60) { others.newFolder().also { folder.root.copyRecursively(it, overwrite = true) } }
        runBlocking(Dispatchers.IO) {
            phones.map { async { start(it) { library -> library.settle() } } }.awaitAll()
        }
    }

    @Test
    fun `an edit saved without its name stays, and the user is told`() =
        test { library ->
            library.refresh()
            assets = listOf(asset(1, edit = edit(settings = settings(quarterTurns = 2))))
            commands = { answer("""{"seq":3,"versionRefused":"tooManyVersions"}""") }
            library.edit(EditChange.Set(turned, "{}", keep = VersionNames("a")), longArrayOf(library.key()))
            assertEquals(RefusedChange("tooManyVersions"), library.refused.first())
            assertEquals(emptyList<String>(), library.names())
            assertEquals(turned, library.asset().edit?.settings)
        }

    @Test
    fun `a change of versions that is refused is taken back and told`() =
        test { library ->
            assets = listOf(asset(1, edit = edit(), versions = listOf(version("a"))))
            library.refresh()
            val refusals =
                listOf(
                    VersionChange.Keep("b") to "too_many_versions",
                    VersionChange.Rename("a", "b") to "version_exists",
                    VersionChange.Rename("a", "b") to "invalid_version_name",
                    VersionChange.Drop("a") to "asset_trashed",
                )
            for ((change, code) in refusals) {
                commands = { refusal(409, code) }
                library.change(change, library.key())
                assertEquals(code, library.refused.first().code)
                assertEquals(listOf("a"), library.names())
            }
            assertFalse("nor is what cannot be", library.change(VersionChange.Rename("x", "y"), library.key()))
            assertEquals("version_not_found", library.refused.first().code)
        }

    @Test
    fun `a server that knows no versions hears nothing of them`() =
        test { library ->
            level = VERSIONS_SINCE - 1
            library.refresh()
            library.edit(EditChange.Set(turned, "{}", keep = VersionNames("a")), longArrayOf(library.key()))
            assertEquals(RefusedChange(VERSIONS_UNKNOWN), library.refused.first())
            assertEquals("the edit is", listOf("""{"type":"setPhotoEdit"}"""), told)
            assertEquals(emptyList<String>(), library.names())

            library.change(VersionChange.Keep("a"), library.key())
            assertEquals(RefusedChange(VERSIONS_UNKNOWN), library.refused.first())
            library.settle()
            assertEquals(1, told.size)
            assertEquals(emptyList<String>(), library.names())

            level = VERSIONS_SINCE
            library.change(VersionChange.Keep("a"), library.key())
            library.settle()
            assertEquals("once it was updated", """{"type":"keepPhotoVersion","name":"a"}""", told.last())
        }

    @Test
    fun `a photo is drawn as it would be in another state, from its file`() =
        test { library ->
            assets = listOf(asset(1, edit = edit(rendering = 0x900, settings = settings(quarterTurns = 1))))
            files = { path -> if (path.endsWith("/preview")) image("file") else refusal(404, "not_found") }
            library.refresh()
            val half = PhotoState(PhotoEdit(quarterTurns = 2, crop = Area(0.0, 0.0, 0.5, 1.0)), "{}")
            assertNull("not from nothing", library.drawnAs(library.key(), half, fetch = false))
            assertEquals("file by 2 within 0.5 at 2048", library.drawnAs(library.key(), half)?.decodeToString())
            assertEquals("file by 2 within 0.5 at 2048", library.drawnAs(library.key(), half, false)?.decodeToString())
            val original = library.drawnAs(library.key(), PhotoState.ORIGINAL)
            assertEquals("file by 0 within 1.0 at 2048", original?.decodeToString())
            assertFalse("nothing of what it shows changed", library.asset().isRedrawn)
        }

    @Test
    fun `a state is not drawn with a look or settings the phone does not know`() =
        test { library ->
            files = { path -> if (path.endsWith("/preview")) image("file") else refusal(404, "not_found") }
            library.refresh()
            val later = """{"adjustments":{"look":{"name":"later","strength":50.0}}}"""
            assertNull(library.drawnAs(library.key(), PhotoState(PhotoEdit.NONE, later)))
            assets = listOf(asset(1, edit = edit(), versions = listOf(version("a", settings(more = ""","glow":1""")))))
            library.refresh()
            val unknown = library.asset().versions.single()
            assertNull(library.drawnAs(library.key(), unknown.state))
        }

    @Test
    fun `the table of an imported look is fetched to draw a state with it`() =
        test { library ->
            val table = "swap"
            val sha256 = table.encodeUtf8().sha256().hex()
            val colour = """{"adjustments":{"look":{"name":"Fjord","lut":"$sha256","strength":50.0}}}"""
            val state = PhotoState(PhotoEdit.NONE, colour)
            files = { path -> if (path.endsWith("/preview")) image("file") else refusal(404, "not_found") }
            library.refresh()
            library.drawnAs(library.key(), PhotoState.ORIGINAL)
            assertNull("the server has none any more", library.drawnAs(library.key(), state))
            files = { refusal(503, "unavailable") }
            assertThrows(ApiException::class.java) { runBlocking { library.drawnAs(library.key(), state) } }
            files = { path -> if (path == "/api/luts/$sha256") answer(table) else refusal(503, "unavailable") }
            val drawn = library.drawnAs(library.key(), state)?.decodeToString()
            assertTrue("$drawn", drawn.orEmpty().endsWith(" of $table for 0 pixels"))
        }
}
