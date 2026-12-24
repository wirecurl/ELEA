package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import okio.ByteString.Companion.encodeUtf8
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.util.concurrent.ConcurrentHashMap

class PresetsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = MockWebServer()
    private val answers = ConcurrentHashMap<String, Pair<Int, String>>()
    private val warm = """[{"id":"${id(1)}","name":"Warm","adjustments":{"temperature":30.0},"added":"later"}]"""
    private val sha256 = "swap".encodeUtf8().sha256().hex()
    private val look = """{"look":{"name":"Swap","lut":"$sha256","strength":100.0}}"""
    private val swap = """[{"id":"${id(2)}","name":"Swap","adjustments":$look}]"""

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val (status, body) =
                        answers["${request.method} ${request.url.encodedPath}"]
                            ?: (404 to """{"error":"none","message":""}""")
                    return MockResponse
                        .Builder()
                        .code(status)
                        .body(body)
                        .build()
                }
            }
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun test(block: suspend (Presets) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, folder.root.resolve("cache"), ME, api, WritingPainter).use { block(it.presets) }
        }

    @Test
    fun `presets outlast the server, with what only a later app knows`() {
        answers["GET /api/presets"] = 200 to warm
        test {
            assertEquals("[]", it.all.first())
            it.refresh()
            assertEquals(warm, it.all.first())
        }
        server.close()
        test {
            assertEquals(warm, it.all.first())
            assertThrows(ApiException.Unreachable::class.java) { runBlocking { it.refresh() } }
            assertEquals(warm, it.all.first())
        }
    }

    @Test
    fun `a table is fetched once and stays as long as a preset or an edit needs it`() {
        answers["GET /api/presets"] = 200 to swap
        answers["GET /api/luts/$sha256"] = 200 to "sw"
        test { assertNull("it came in part", it.table(sha256)) }
        answers["GET /api/luts/$sha256"] = 200 to "swap"
        test {
            it.refresh()
            assertNull(it.table(sha256, fetch = false))
            assertArrayEquals("swap".toByteArray(), it.table(sha256))
        }
        answers.remove("GET /api/luts/$sha256")
        answers["GET /api/presets"] = 200 to "[]"
        Database(folder.root.resolve("libraries/$ME/library.sqlite")).use { store ->
            store.write {
                it.run("INSERT INTO changes (id, command_id, field, value) VALUES (1, 'c1', 'photo_edit', 1)")
                val settings = settings(more = ""","adjustments":$look""")
                it.run("INSERT INTO change_edits (asset_id, change_id, settings) VALUES (?, 1, ?)", id(1), settings)
            }
        }
        test {
            it.refresh()
            assertArrayEquals("the edit does", "swap".toByteArray(), it.table(sha256))
        }
        Database(folder.root.resolve("libraries/$ME/library.sqlite")).use { store ->
            store.write { it.run("DELETE FROM changes") }
        }
        answers["GET /api/presets"] = 200 to warm
        test {
            it.refresh()
            assertNull("nobody does", it.table(sha256))
        }
    }

    @Test
    fun `there is no table of another name`() =
        test {
            assertNull(it.table(sha256))
            assertNull("which would be another address", it.table("../assets"))
            assertEquals(1, server.requestCount)
        }

    @Test
    fun `light and colour are kept as a preset`() {
        answers["POST /api/presets"] = 201 to "{}"
        answers["GET /api/presets"] = 200 to warm
        test {
            it.create("Warm", null, """{"temperature":30.0}""")
            assertEquals(warm, it.all.first())
        }
        assertEquals(
            Json.parseToJsonElement("""{"name":"Warm","group":null,"adjustments":{"temperature":30.0}}"""),
            Json.parseToJsonElement(
                server
                    .takeRequest()
                    .body
                    ?.utf8()
                    .orEmpty(),
            ),
        )
        answers["GET /api/presets"] = 500 to "broken"
        test { it.create("Warm", "Mine", """{"temperature":30.0}""") }
        answers["POST /api/presets"] = 409 to """{"error":"too_many_presets","message":""}"""
        test {
            val refusal =
                assertThrows(ApiException.Refused::class.java) { runBlocking { it.create("Warm", null, "{}") } }
            assertEquals("too_many_presets", refusal.code)
        }
    }
}
