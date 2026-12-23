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
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds

class AlbumMembersTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = MockWebServer()

    /** What was to be changed, as `METHOD path body`. */
    private val asked = CopyOnWriteArrayList<String>()
    private val answers = ConcurrentHashMap<String, Pair<Int, String>>()
    private val album = "api/albums/${id(9)}"
    private val sharing =
        """
        {"owner":${user()},"allowDownloads":true,"members":[
         {"user":${user(BEN, "Ben")},"role":"contributor","addedAt":"2024-06-01T00:00:00Z","assetCount":3},
         {"user":${user(id(77), "Cleo")},"role":"viewer","addedAt":"2024-06-01T00:00:00Z","assetCount":0}]}
        """

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse {
                    val name = "${request.method} ${request.url.encodedPath.trimStart('/')}"
                    if (request.method != "GET") asked += "$name ${request.body?.utf8().orEmpty()}".trim()
                    val (status, body) = answers[name] ?: (404 to """{"error":"not_found","message":""}""")
                    return MockResponse
                        .Builder()
                        .code(status)
                        .body(body)
                        .build()
                }
            }
        answers["GET api/sync"] = 200 to page()
        answers["GET api/albums"] = 200 to "[${told(9)}]"
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun test(block: suspend (Library) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, folder.newFolder(), ME, api, WritingPainter).use {
                withTimeout(20.seconds) { block(it) }
            }
        }

    @Test
    fun `tells whom an album is shared with`() =
        test { library ->
            answers["GET $album/sharing"] = 200 to sharing
            val told = library.albumMembers.of(id(9))
            assertEquals("Anna" to true, told.owner.name to told.allowDownloads)
            assertEquals(
                listOf(Triple("Ben", true, 3), Triple("Cleo", false, 0)),
                told.members.map { Triple(it.user.name, it.canAdd, it.assetCount) },
            )
        }

    @Test
    fun `shares, changes, and ends it as the server wants it, and the list follows`() =
        test { library ->
            answers["PUT $album/members/$BEN"] = 200 to sharing
            answers["PUT $album/sharing"] = 200 to sharing
            answers["DELETE $album/members/$BEN"] = 204 to ""
            answers["DELETE $album/members/$ME"] = 204 to ""

            assertEquals(
                2,
                library.albumMembers
                    .put(id(9), BEN, canAdd = true)
                    .members.size,
            )
            library.albumMembers.put(id(9), BEN, canAdd = false, acceptsFuturePhotos = true)
            library.albumMembers.allowDownloads(id(9), false)
            library.albumMembers.remove(id(9), BEN)
            assertEquals(1, library.albums().first().size)
            answers["GET api/albums"] = 200 to "[]"
            library.albumMembers.leave(id(9))
            assertEquals("gone by the time it is done", 0, library.albums().first().size)

            assertEquals(
                listOf(
                    """PUT $album/members/$BEN {"role":"contributor","acceptsFuturePhotos":false}""",
                    """PUT $album/members/$BEN {"role":"viewer","acceptsFuturePhotos":true}""",
                    """PUT $album/sharing {"allowDownloads":false}""",
                    "DELETE $album/members/$BEN",
                    "DELETE $album/members/$ME",
                ),
                asked,
            )
        }

    @Test
    fun `an album that leaves people or places out says so`() =
        test { library ->
            fun criteria(rule: String) {
                answers["GET $album/criteria"] =
                    200 to """{"rule":{"version":1,"scope":"all"$rule},"gone":{"people":[],"places":[],"albums":[]}}"""
            }
            criteria(""","people":["$BEN"],"withoutPeople":[],"withoutPlaces":[]""")
            assertFalse(library.albumMembers.leavesOut(id(9)))
            criteria("")
            assertFalse(library.albumMembers.leavesOut(id(9)))
            criteria(""","withoutPeople":["$BEN"]""")
            assertTrue(library.albumMembers.leavesOut(id(9)))
            criteria(""","withoutPlaces":[12]""")
            assertTrue(library.albumMembers.leavesOut(id(9)))
        }

    @Test
    fun `without a connection nothing is shared or ended`() {
        test { it.refresh() }
        server.close()
        test { library ->
            listOf<suspend () -> Unit>(
                { library.albumMembers.of(id(9)) },
                { library.albumMembers.put(id(9), BEN, canAdd = false) },
                { library.albumMembers.remove(id(9), BEN) },
                { library.albumMembers.leave(id(9)) },
                { library.albumMembers.leavesOut(id(9)) },
            ).forEach { ask -> assertThrows(ApiException.Unreachable::class.java) { runBlocking { ask() } } }
            assertEquals("still there", 1, library.albums().first().size)
        }
    }
}
