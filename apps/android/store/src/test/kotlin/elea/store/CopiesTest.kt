package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.core.PhotoEdit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.runBlocking
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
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
import java.io.File

class CopiesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = MockWebServer()
    private lateinit var database: Database
    private val file by lazy { folder.root.resolve("copies.json") }

    /** What else the server heard, when it was asked for copies. */
    private var delivered = 0

    @Before
    fun start() {
        server.startOnLoopback()
        database = Database(folder.root.resolve("library.sqlite"))
        val mirror = Mirror(database)
        val page = page(libraries = listOf(library()), assets = listOf(asset(1), asset(2)))
        mirror.apply(parsed(page), Changes(database).beginSync())
    }

    @After
    fun stop() {
        database.close()
        server.close()
    }

    private fun test(block: suspend (Copies) -> Unit) =
        runBlocking {
            val requests =
                object : Requests {
                    override val scope: CoroutineScope = this@runBlocking

                    override suspend fun <T> answered(ask: suspend () -> T): T = ask()

                    override suspend fun refresh() = error("nothing here changes")
                }
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            block(Copies(api, requests, database, file) { delivered += 1 })
        }

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun answer(
        body: String,
        status: Int = 200,
    ) = server.enqueue(
        MockResponse
            .Builder()
            .code(status)
            .body(body)
            .build(),
    )

    private fun refuse(
        status: Int,
        code: String,
    ) = answer("""{"error":"$code","message":""}""", status)

    private fun file(disposition: String?) =
        server.enqueue(
            MockResponse
                .Builder()
                .body("copy")
                .addHeader("Content-Type", "image/jpeg")
                .apply { if (disposition != null) addHeader("Content-Disposition", disposition) }
                .build(),
        )

    private val order by lazy { CopyOrder("c1", mapOf(key(1) to id(1), key(2) to id(2))) }

    private suspend fun Copies.order(wish: CopyWish) = order(listOf(key(2), key(1)), wish)

    @Test
    fun `orders what was wished for, in that order, once the server knows all`() =
        test { copies ->
            answer("""{"id":"c1"}""", 201)
            val full = CopyWish(longestSide = null, keepsPlace = false, text = null)
            assertEquals(CopyOrder("c1", mapOf(key(2) to id(2), key(1) to id(1))), copies.order(full))
            assertEquals(1, delivered)
            val plain = server.takeRequest()
            assertEquals("POST /api/copies", "${plain.method} ${plain.url.encodedPath}")
            assertEquals(
                Json.parseToJsonElement("""{"assetIds":["${id(2)}","${id(1)}"],"keepPlace":false}"""),
                Json.parseToJsonElement(plain.body?.utf8().orEmpty()),
            )

            answer("""{"id":"c2"}""", 201)
            copies.order(CopyWish(2048, keepsPlace = true, text = "© Anna"))
            assertEquals(
                Json.parseToJsonElement(
                    """{"assetIds":["${id(2)}","${id(1)}"],"longestSide":2048,"keepPlace":true,"text":"© Anna"}""",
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
    fun `orders the versions of a photo as the server has them, and gets each`() =
        test { copies ->
            val turned = PhotoState(PhotoEdit.NONE.copy(quarterTurns = 1), """{"adjustments":{"exposure":1.0}}""")
            val wish = CopyWish(2048, keepsPlace = false, text = null, listOf(turned, PhotoState.ORIGINAL))
            assertEquals(listOf(CopyItem(7, 0), CopyItem(7, 1)), wish.itemsOf(listOf(7)))
            answer("""{"id":"c1"}""", 201)
            val order = copies.order(listOf(key(1)), wish) ?: error("no order")
            val sent =
                Json
                    .parseToJsonElement(
                        server
                            .takeRequest()
                            .body
                            ?.utf8()
                            .orEmpty(),
                    ).jsonObject
            assertEquals("""["${id(1)}"]""", sent["assetIds"].toString())
            val states = sent.getValue("versions").jsonArray.map { it.jsonObject }
            assertEquals(wish.versions.map { it.settings.toSend.first }, states.map { it["edit"] })
            assertEquals(listOf(setOf("edit"), setOf("edit")), states.map { it.keys })

            answer("""{"total":2,"made":1,"failed":[],"failedVersions":[0]}""")
            val progress = copies.progress(order)
            assertEquals(setOf(CopyItem(key(1), 0)) to true, progress.failed to progress.isDone)
            server.takeRequest()
            file("inline; filename=\"x\"; filename*=UTF-8''x%20%282%29.jpg")
            assertEquals("x (2).jpg", copies.save(order, CopyItem(key(1), 1), folder.newFolder()) { }?.file?.name)
            val url = server.takeRequest().url
            assertEquals("/api/copies/c1/files/${id(1)}?version=1", "${url.encodedPath}?${url.query}")

            refuse(404, "version_not_found")
            val refused =
                assertThrows(ApiException.Refused::class.java) {
                    runBlocking { copies.order(listOf(key(1)), wish) }
                }
            assertEquals("the photo is still there", "version_not_found", refused.code)
        }

    @Test
    fun `orders nothing once one of them is gone`() =
        test { copies ->
            val wish = CopyWish(2048, keepsPlace = false, text = null)
            assertNull("the phone knows", copies.order(listOf(key(1), 4711), wish))
            assertEquals(0, server.requestCount)
            refuse(404, "asset_not_found")
            assertNull("the server says so", copies.order(wish))

            refuse(429, "too_many_copies")
            val refused =
                assertThrows(ApiException.Refused::class.java) { runBlocking { copies.order(wish) } }
            assertEquals("too_many_copies", refused.code)
        }

    @Test
    fun `tells how far they are, and which failed`() =
        test { copies ->
            answer("""{"total":2,"made":1,"failed":[]}""")
            val halfway = copies.progress(order)
            assertEquals(CopyProgress(2, 1, emptySet()), halfway)
            assertEquals(false, halfway.isDone)
            assertEquals("/api/copies/c1", server.takeRequest().url.encodedPath)
            answer("""{"total":2,"made":1,"failed":["${id(2)}"]}""")
            val done = copies.progress(order)
            assertEquals(setOf(CopyItem(key(2))), done.failed)
            assertTrue(done.isDone)
        }

    @Test
    fun `saves a copy under the name the server gives it, wherever that points`() =
        test { copies ->
            suspend fun saved(): File? =
                copies
                    .save(order, CopyItem(key(1)), folder.newFolder()) { }
                    ?.also { assertEquals("image/jpeg", it.mimeType) }
                    ?.file

            file("inline; filename=\"K_ln+1-2048.jpg\"; filename*=UTF-8''K%C3%B6ln+1-2048.jpg")
            val named = saved()
            assertEquals("Köln+1-2048.jpg" to "copy", named?.name to named?.readText())
            assertEquals("/api/copies/c1/files/${id(1)}", server.takeRequest().url.encodedPath)
            file("inline; filename=\"x\"; filename*=UTF-8''..%2F..%2Fx.jpg")
            assertEquals("_.._x.jpg", saved()?.name)
        }

    @Test
    fun `leaves nothing of a copy that did not arrive`() =
        test { copies ->
            val directory = folder.newFolder()

            suspend fun save() = copies.save(order, CopyItem(key(1)), directory) { }

            refuse(404, "asset_not_found")
            assertNull("the user does not see it any more", save())
            file(null)
            assertThrows("a hotel", ApiException.Unexpected::class.java) { runBlocking { save() } }
            file("inline; filename=\"x\"; filename*=UTF-8''%zz")
            assertThrows(ApiException.Unexpected::class.java) { runBlocking { save() } }
            refuse(404, "copy_not_found")
            assertThrows(ApiException.Refused::class.java) { runBlocking { save() } }
            assertEquals(0, directory.listFiles()?.size)

            val gone = directory.resolve("gone")
            file("inline; filename=\"x\"; filename*=UTF-8''x.jpg")
            assertThrows("no room", NoRoom::class.java) {
                runBlocking { copies.save(order, CopyItem(key(1)), gone) { } }
            }
        }

    @Test
    fun `lets go of copies, whether the server listens or not`() {
        server.enqueue(MockResponse.Builder().code(204).build())
        test { copies -> copies.forget(order) }
        val request = server.takeRequest()
        assertEquals("DELETE /api/copies/c1", "${request.method} ${request.url.encodedPath}")
        refuse(404, "copy_not_found")
        test { copies -> copies.forget(order) }
    }

    @Test
    fun `remembers size and text, and suggests the smallest at first`() =
        test { copies ->
            assertEquals(LastCopies(2048, ""), copies.last())
            for (last in listOf(LastCopies(null, "Anna"), LastCopies(4096, ""), LastCopies(2048, "a"))) {
                copies.remember(last)
                assertEquals(last, copies.last())
            }
            file.writeText("[")
            assertEquals("damaged", LastCopies(), copies.last())
            file.writeText("""{"longestSide":1024,"colour":"red"}""")
            assertEquals("of a later version", LastCopies(1024, ""), copies.last())
        }
}
