package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.core.ServerInfo
import kotlinx.coroutines.runBlocking
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ServerLevelTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = MockWebServer()
    private val file by lazy { folder.root.resolve("editing") }

    @Before
    fun start() = server.startOnLoopback()

    @After
    fun stop() = server.close()

    private fun editing() = ServerLevel(ApiClient(OkHttpClient(), server.url("/"), "secret"), file, ServerInfo::editing)

    private fun answer(more: String) {
        val info = """{"version":"1.0.0","needsSetup":false,"passkeys":true$more}"""
        server.enqueue(MockResponse.Builder().body(info).build())
    }

    @Test
    fun `what the server draws outlasts it`() {
        val editing = editing()
        assertEquals(0, editing.level.value)
        answer(""","editing":1""")
        runBlocking { editing.refresh() }
        assertEquals(1, editing.level.value)
        assertEquals("/api/server", server.takeRequest().url.encodedPath)
        val later = editing()
        assertEquals(1, later.level.value)
        server.close()
        assertThrows(ApiException.Unreachable::class.java) { runBlocking { later.refresh() } }
        assertEquals(1, later.level.value)
    }

    @Test
    fun `a server too old to say it, or taken back to such a version, draws none of it`() {
        file.writeText("1")
        val editing = editing()
        answer("")
        runBlocking { editing.refresh() }
        assertEquals(0, editing.level.value)
        assertEquals(0, editing().level.value)
        file.writeText("much")
        assertEquals(0, editing().level.value)
    }
}
