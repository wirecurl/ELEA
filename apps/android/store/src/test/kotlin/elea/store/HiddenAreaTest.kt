package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.LocalDateTime
import java.time.ZoneOffset
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

class HiddenAreaTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }
    private val server = MockWebServer()

    /** What the server has, as it writes it, by number. */
    private val hidden = LinkedHashMap<Int, String>()

    @Volatile private var isOpen = false

    @Volatile private var key: String? = null
    private val asked = CopyOnWriteArrayList<String>()

    /** Answers in place of the server unless it is null. */
    @Volatile
    private var instead: (RecordedRequest) -> MockResponse? = { null }

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse = instead(request) ?: answer(request)
            }
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun answer(
        status: Int,
        body: String = "",
    ) = MockResponse
        .Builder()
        .code(status)
        .body(body)
        .build()

    private fun refusal(
        status: Int,
        code: String,
    ) = answer(status, """{"error":"$code","message":""}""")

    private fun RecordedRequest.json() = Json.parseToJsonElement(body?.utf8().orEmpty()).jsonObject

    private fun RecordedRequest.text(name: String) = json()[name]?.jsonPrimitive?.content

    private fun answer(request: RecordedRequest): MockResponse {
        val what = "${request.method} ${request.url.encodedPath}"
        if (what == "GET /api/sync") return answer(200, page(libraries = listOf(library())))
        if ("hidden" in what || "confirmation" in what) asked += what
        return when (what) {
            "POST /api/me/confirmation" -> {
                if (request.text("password") != "secret") return refusal(403, "wrong_password")
                assertEquals("hidden", request.text("purpose"))
                isOpen = true
                answer(204)
            }

            "POST /api/hidden/key" -> {
                if (key == null || request.text("key") != key) return refusal(403, "wrong_key")
                isOpen = true
                answer(204)
            }

            "DELETE /api/hidden/key" -> {
                key = null
                answer(204)
            }

            "DELETE /api/hidden/open" -> {
                isOpen = false
                answer(204)
            }

            else -> {
                if (isOpen) inside(request) else refusal(403, "confirmation_required")
            }
        }
    }

    private fun inside(request: RecordedRequest): MockResponse =
        when (val path = request.url.encodedPath.removePrefix("/api/hidden/")) {
            "key" -> {
                key = "key ${asked.size}"
                answer(200, """{"key":"$key"}""")
            }

            "assets" -> {
                val offset = request.url.queryParameter("offset")?.toInt() ?: 0
                val limit = checkNotNull(request.url.queryParameter("limit")).toInt()
                val shown = hidden.values.drop(offset).take(limit)
                answer(200, """{"assets":$shown,"hasMore":${hidden.size > offset + limit}}""")
            }

            else -> {
                if (request.method == "POST") change(path.removePrefix("assets/"), request) else answer(200, path)
            }
        }

    private fun change(
        what: String,
        request: RecordedRequest,
    ): MockResponse {
        val numbers =
            request.json().getValue("assetIds").jsonArray.map {
                it.jsonPrimitive.content
                    .takeLast(12)
                    .toInt(16)
            }
        if (!hidden.keys.containsAll(numbers)) return refusal(404, "assets_not_found")
        numbers.forEach {
            when (what) {
                "trash" -> hidden[it] = photo(it, trashedBy = user())
                "restore" -> hidden[it] = photo(it)
                else -> hidden.remove(it)
            }
        }
        return answer(204)
    }

    private fun photo(
        number: Int,
        taken: String? = "2024-05-01T12:00:00",
        library: String = PERSONAL,
        contributor: String = ME,
        kind: String = "image",
        live: Boolean = false,
        trashedBy: String? = null,
    ) = """
        {"asset":{"id":"${id(number)}","libraryId":"$library","contributorId":"$contributor","kind":"$kind",
          "aspectRatio":1.5,"thumbhash":"3OcRJYB4d3h/iIeHeEh3eIhw+j3A","durationMs":${if (kind == "video") 9000 else null},
          "capture":${taken?.let { """{"local":"$it","offsetSeconds":null,"source":"unknown"}""" }},
          "favourite":true,"livePhoto":$live,"raw":false,"stack":null},
         "createdAt":"2024-06-01T10:00:00Z",
         "trash":${trashedBy?.let { """{"trashedBy":$it,"expiresAt":"2024-07-01T00:00:00Z","daysLeft":30}""" }}}
        """

    private fun test(block: suspend (Library) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "token")
            Library.open(folder.root, cache, ME, api, WritingPainter).use { library ->
                withTimeout(20.seconds) {
                    library.refresh()
                    block(library)
                }
            }
        }

    private val HiddenArea.open get() = state.value as HiddenArea.State.Open

    private val HiddenArea.numbers get() = open.photos?.map { it.id.takeLast(12).toInt(16) }

    private suspend fun HiddenArea.opened() = also { openWithPassword("secret") }.also { load() }

    /** Waits until the server was told what is only told and not waited for. */
    private suspend fun heard(what: String) = withTimeout(5.seconds) { while (what !in asked) delay(5.milliseconds) }

    private fun at(text: String) = LocalDateTime.parse(text).toInstant(ZoneOffset.UTC).toEpochMilli()

    @Test
    fun `is closed until the password is right`() =
        test { library ->
            val area = library.hidden
            hidden[1] = photo(1)
            area.load()
            assertSame(HiddenArea.State.Closed, area.state.value)
            assertEquals("asks for nothing", emptyList<String>(), asked)

            val wrong = assertThrows(ApiException.Refused::class.java) { runBlocking { area.openWithPassword("no") } }
            assertEquals("wrong_password", wrong.code)
            assertSame(HiddenArea.State.Closed, area.state.value)

            area.openWithPassword("secret")
            assertNull("nothing is known yet", area.open.photos)
            area.load()
            assertEquals(listOf(1), area.numbers)
        }

    @Test
    fun `tells all there is of what is hidden`() =
        test { library ->
            hidden[1] = photo(1, kind = "video")
            hidden[2] = photo(2, library = SHARED, contributor = BEN, live = true, trashedBy = user(BEN, "Ben"))
            hidden[3] = photo(3, library = SHARED, taken = null, trashedBy = user())
            val photos =
                checkNotNull(
                    library.hidden
                        .opened()
                        .open.photos,
                )

            assertEquals(
                listOf(at("2024-05-01T12:00:00"), at("2024-06-01T10:00:00")),
                photos.drop(1).map { it.takenAt },
            )
            assertEquals(listOf(false, true, true), photos.map { it.isShared })
            assertEquals("who alone deletes it for good", listOf(false, true, false), photos.map { it.isForeign })
            assertEquals(
                listOf(null, Expiry(at("2024-07-01T00:00:00"), "Ben"), Expiry(at("2024-07-01T00:00:00"), null)),
                photos.map { it.expiry },
            )

            val timeline = photos.timeline()
            assertEquals(photos.map { it.key }, (0..2).map(timeline::key))
            assertEquals(photos.map { it.expiry }, (0..2).map(timeline::expiry))
            assertEquals(listOf(true, false, false), (0..2).map(timeline::isVideo))
            assertEquals(listOf(false, true, false), (0..2).map(timeline::isLive))
            assertEquals(listOf(9000, null, null), (0..2).map(timeline::durationMs))
            assertEquals(1.5f, timeline.ratio(0))
            assertArrayEquals(photos[0].thumbhash, timeline.thumbhash(0))
        }

    @Test
    fun `asks for all pages`() =
        test { library ->
            (1..1100).forEach { hidden[it] = photo(it) }
            assertEquals((1..1100).toList(), library.hidden.opened().numbers)
        }

    @Test
    fun `closing forgets at once and tells the server`() =
        test { library ->
            hidden[1] = photo(1)
            val area = library.hidden.opened()
            area.close()
            assertSame(HiddenArea.State.Closed, area.state.value)
            heard("DELETE /api/hidden/open")

            area.opened()
            assertEquals("the server heard of the closing before", listOf(1), area.numbers)
            area.close()
            area.close()
            area.opened()
            assertEquals("told once", 2, asked.count { it == "DELETE /api/hidden/open" })
        }

    @Test
    fun `an answer from before it was closed tells nothing any more`() =
        test { library ->
            hidden[1] = photo(1)
            val area = library.hidden
            area.openWithPassword("secret")
            val requested = CountDownLatch(1)
            val closed = CountDownLatch(1)
            instead = { request ->
                if (request.url.encodedPath == "/api/hidden/assets") {
                    requested.countDown()
                    closed.await(10, TimeUnit.SECONDS)
                }
                null
            }
            coroutineScope {
                val late = async { area.load() }
                withContext(Dispatchers.IO) { requested.await() }
                // The server is told later, so it still answers with what there is.
                area.close()
                isOpen = true
                closed.countDown()
                late.await()
            }
            assertSame(HiddenArea.State.Closed, area.state.value)
        }

    @Test
    fun `who leaves while it is being opened leaves it closed`() =
        test { library ->
            val requested = CountDownLatch(1)
            val left = CountDownLatch(1)
            instead = { request ->
                if (request.url.encodedPath == "/api/me/confirmation") {
                    isOpen = true
                    requested.countDown()
                    left.await(10, TimeUnit.SECONDS)
                }
                null
            }
            coroutineScope {
                val opening = launch { library.hidden.openWithPassword("secret") }
                withContext(Dispatchers.IO) { requested.await() }
                opening.cancelAndJoin()
                left.countDown()
            }
            heard("DELETE /api/hidden/open")
            assertSame(HiddenArea.State.Closed, library.hidden.state.value)
        }

    @Test
    fun `closes when the server has closed it by itself, whatever was asked for`() =
        test { library ->
            hidden[1] = photo(1)
            val area = library.hidden
            val asks =
                listOf<suspend () -> Unit>(
                    { area.keepOpen() },
                    { area.thumbnail(id(1)) },
                    { area.unhide(listOf(id(1))) },
                    { area.newKey() },
                )
            for (ask in asks) {
                area.opened()
                isOpen = false
                val refusal = assertThrows(ApiException.Refused::class.java) { runBlocking { ask() } }
                assertEquals("confirmation_required", refusal.code)
                assertSame(HiddenArea.State.Closed, area.state.value)
            }
            area.opened()
            isOpen = false
            area.load()
            assertSame(HiddenArea.State.Closed, area.state.value)
        }

    @Test
    fun `out of reach it says so and keeps what it told`() =
        test { library ->
            hidden[1] = photo(1)
            val area = library.hidden.opened()
            instead = { answer(503) }
            area.load()
            assertEquals(listOf(1), area.numbers)
            assertTrue(area.open.failure is ApiException.Unexpected)

            instead = { null }
            area.load()
            assertNull(area.open.failure)
        }

    @Test
    fun `a key opens it in place of the password until it is forgotten`() =
        test { library ->
            hidden[1] = photo(1)
            val area = library.hidden.opened()
            val key = area.newKey()
            area.close()
            area.openWithKey(key)
            area.load()
            assertEquals(listOf(1), area.numbers)

            area.forgetKey()
            area.close()
            val refusal = assertThrows(ApiException.Refused::class.java) { runBlocking { area.openWithKey(key) } }
            assertEquals("wrong_key", refusal.code)
            assertSame(HiddenArea.State.Closed, area.state.value)
        }

    @Test
    fun `changes what is hidden and tells what became of it`() =
        test { library ->
            (1..3).forEach { hidden[it] = photo(it) }
            val area = library.hidden.opened()

            area.unhide(listOf(id(1)))
            assertEquals(listOf(2, 3), area.numbers)
            area.trash(listOf(id(2)))
            assertEquals(listOf(true, false), area.open.photos?.map { it.expiry != null })
            area.restore(listOf(id(2)))
            assertEquals(listOf(false, false), area.open.photos?.map { it.expiry != null })
            area.delete(listOf(id(2), id(3)))
            assertEquals(emptyList<Int>(), area.numbers)
        }

    @Test
    fun `what comes back is there in the library as well`() =
        test { library ->
            hidden[1] = photo(1)
            val area = library.hidden.opened()
            instead = { request ->
                answer(200, page(assets = listOf(asset(1)), cursor = "2"))
                    .takeIf { request.url.encodedPath == "/api/sync" }
            }
            area.unhide(listOf(id(1)))
            assertEquals(1, library.timeline(TimelineView.LIBRARY).first { it.size > 0 }.size)
        }

    @Test
    fun `its pictures come from the area alone, and none is ever written`() =
        test { library ->
            hidden[1] = photo(1)
            val area = library.hidden.opened()
            assertEquals("assets/${id(1)}/thumbnail", area.thumbnail(id(1))?.decodeToString())
            assertEquals("assets/${id(1)}/preview", area.preview(id(1))?.decodeToString())
            instead = { refusal(404, "not_ready") }
            assertNull(area.preview(id(1)))
            instead = { null }

            val video = area.video(id(1), setOf(VideoCodec.H264), original = false)
            assertEquals("/api/hidden/assets/${id(1)}/video", video.best.encodedPath)
            assertEquals(
                emptyList<String>(),
                cache
                    .walk()
                    .filter { it.isFile }
                    .map { it.name }
                    .toList(),
            )
            val stored = folder.root.walk().filter { it.isFile }
            assertFalse(stored.any { id(1) in it.readBytes().decodeToString() })
        }
}
