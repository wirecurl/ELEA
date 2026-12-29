package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.Instant

class AlbumLinksTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = MockWebServer()
    private val api by lazy { ApiClient(OkHttpClient(), server.url("/elea/"), "secret") }

    @Before
    fun start() = server.startOnLoopback()

    @After
    fun stop() = server.close()

    private fun answer(
        status: Int,
        body: String,
    ) = server.enqueue(
        MockResponse
            .Builder()
            .code(status)
            .body(body)
            .build(),
    )

    private fun created(url: String?) =
        """
        {"link":{"id":"${id(1)}","label":null,"createdAt":"2026-01-01T00:00:00Z","expiresAt":null,"hasPassword":false,
         "allowDownloads":false},"token":"tok_en-1","url":${url?.let { "\"$it\"" }}}
        """

    @Test
    fun `lists the links of an album`() {
        answer(
            200,
            """
            [{"id":"${id(1)}","label":"Grandma","createdAt":"2026-01-01T00:00:00Z",
              "expiresAt":"2026-02-01T22:59:59Z","hasPassword":true,"allowDownloads":true},
             {"id":"${id(2)}","label":null,"createdAt":"2026-01-01T00:00:00Z","expiresAt":null,"hasPassword":false,
              "allowDownloads":true,"access":"viewAndAdd","originals":false},
             {"id":"${id(3)}","label":null,"createdAt":"2026-01-01T00:00:00Z","expiresAt":null,"hasPassword":false,
              "allowDownloads":false,"access":"add"}]
            """,
        )
        val links = runBlocking { api.albumLinks(id(9)) }

        val made = Instant.parse("2026-01-01T00:00:00Z").toEpochMilli()
        val ends = Instant.parse("2026-02-01T22:59:59Z").toEpochMilli()
        assertEquals(
            listOf(
                AlbumLink(id(1), "Grandma", made, ends, hasPassword = true, allowDownloads = true),
                AlbumLink(id(2), null, made, null, false, allowDownloads = true, LinkAccess.VIEW_AND_ADD, false),
                AlbumLink(id(3), null, made, null, false, allowDownloads = false, LinkAccess.ADD),
            ),
            links,
        )
        assertEquals("/elea/api/albums/${id(9)}/links", server.takeRequest().url.encodedPath)
    }

    @Test
    fun `makes a link and answers with the address the server is known by`() {
        answer(201, created("https://photos.example.com/s/tok_en-1"))
        val ends = Instant.parse("2026-02-01T22:59:59Z").toEpochMilli()
        val address =
            runBlocking {
                api
                    .createAlbumLink(
                        id(9),
                        NewAlbumLink(
                            "Grandma",
                            ends,
                            "correct horse",
                            true,
                            LinkAccess.VIEW_AND_ADD,
                            acceptsFuturePhotos = true,
                            originals = false,
                        ),
                    )
            }

        assertEquals("https://photos.example.com/s/tok_en-1", address)
        val request = server.takeRequest()
        assertEquals("POST", request.method)
        assertEquals(
            Json.parseToJsonElement(
                """
                {"label":"Grandma","expiresAt":"2026-02-01T22:59:59Z","password":"correct horse",
                 "allowDownloads":true,"access":"viewAndAdd","acceptsFuturePhotos":true,"originals":false}
                """,
            ),
            Json.parseToJsonElement(request.body?.utf8().orEmpty()),
        )
    }

    @Test
    fun `without one the address is that of the server as the phone reaches it`() {
        answer(201, created(url = null))
        val address = runBlocking { api.createAlbumLink(id(9), NewAlbumLink(null, null, null, false)) }
        assertEquals(server.url("/elea/s/tok_en-1").toString(), address)
        assertEquals(
            Json.parseToJsonElement(
                """
                {"label":null,"expiresAt":null,"password":null,"allowDownloads":false,"access":"view",
                 "acceptsFuturePhotos":false}
                """,
            ),
            Json.parseToJsonElement(
                server
                    .takeRequest()
                    .body
                    ?.utf8()
                    .orEmpty(),
            ),
        )
    }

    @Test
    fun `a password does not show in the text of a link`() {
        assertFalse("horse" in NewAlbumLink(null, null, "correct horse", false).toString())
        val password = Becomes("correct horse")
        assertFalse("horse" in "$password ${AlbumLinkChange(password = password)}")
    }

    @Test
    fun `changes only what is to change, and takes away what becomes nothing`() {
        fun sent(change: AlbumLinkChange): String? {
            answer(
                200,
                """{"id":"${id(1)}","label":null,"createdAt":"2026-01-01T00:00:00Z","expiresAt":null,
                   "hasPassword":false,"allowDownloads":false,"access":"view"}""",
            )
            runBlocking { api.changeAlbumLink(id(9), id(1), change) }
            val request = server.takeRequest()
            assertEquals("PATCH", request.method)
            assertEquals("/elea/api/albums/${id(9)}/links/${id(1)}", request.url.encodedPath)
            return request.body?.utf8()
        }
        assertEquals("""{"access":"add"}""", sent(AlbumLinkChange(access = LinkAccess.ADD)))
        assertEquals("""{"originals":true}""", sent(AlbumLinkChange(originals = true)))
        assertEquals(
            """{"label":null,"expiresAt":null,"password":null}""",
            sent(AlbumLinkChange(Becomes(null), Becomes(null), Becomes(null))),
        )
        val ends = Instant.parse("2026-02-01T22:59:59Z").toEpochMilli()
        assertEquals(
            """{"label":"Ben","expiresAt":"2026-02-01T22:59:59Z","password":"correct horse","allowDownloads":false}""",
            sent(AlbumLinkChange(Becomes("Ben"), Becomes(ends), Becomes("correct horse"), allowDownloads = false)),
        )
    }

    @Test
    fun `says why a link was not changed`() {
        answer(404, """{"error":"link_not_found","message":""}""")
        val refusal =
            assertThrows(ApiException.Refused::class.java) {
                runBlocking { api.changeAlbumLink(id(9), id(1), AlbumLinkChange(allowDownloads = true)) }
            }
        assertEquals("link_not_found", refusal.code)
    }

    @Test
    fun `revokes a link`() {
        answer(204, "")
        runBlocking { api.revokeAlbumLink(id(9), id(1)) }
        val request = server.takeRequest()
        assertEquals("DELETE", request.method)
        assertEquals("/elea/api/albums/${id(9)}/links/${id(1)}", request.url.encodedPath)
    }

    @Test
    fun `asks whether guests may add photos, without fetching what they sent`() {
        answer(200, """{"enabled":true,"waiting":3,"refused":0,"files":[],"batches":[],"hasMore":true}""")
        assertTrue(runBlocking { api.guestSummary().enabled })
        assertEquals("/elea/api/guest-files?limit=1", server.takeRequest().target)
        answer(200, """{"enabled":false,"waiting":0,"refused":0,"files":[],"batches":[],"hasMore":false}""")
        assertFalse(runBlocking { api.guestSummary().enabled })
    }

    @Test
    fun `says what the server says about an album it does not know, and notices a sign-out`() =
        runBlocking {
            Library.open(folder.root, folder.newFolder(), ME, api, WritingPainter).use { library ->
                answer(404, """{"error":"album_not_found","message":""}""")
                val missing = assertThrows(ApiException.Refused::class.java) { ask(library) }
                assertEquals("album_not_found", missing.code)
                assertFalse(library.status.value.signedOut)

                answer(401, """{"error":"unauthenticated","message":""}""")
                assertThrows(ApiException.Refused::class.java) { ask(library) }
                assertTrue(library.status.value.signedOut)
            }
        }

    private fun ask(library: Library) {
        runBlocking { library.albumLinks(id(9)) }
    }
}
