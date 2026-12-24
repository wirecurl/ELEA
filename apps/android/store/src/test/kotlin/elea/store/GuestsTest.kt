package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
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
import mockwebserver3.SocketEffect
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.time.Instant
import java.util.concurrent.CopyOnWriteArrayList
import java.util.concurrent.CountDownLatch
import kotlin.time.Duration.Companion.seconds

class GuestsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }
    private val server = MockWebServer()

    /** The numbers of the files the server has. */
    private val waiting = CopyOnWriteArrayList<Int>()
    private val refused = CopyOnWriteArrayList<Int>()
    private val videos = CopyOnWriteArrayList<Int>()

    /** The paths of everything that was asked about guests. */
    private val asked = CopyOnWriteArrayList<String>()

    /** How many files each decision was about. */
    private val decided = CopyOnWriteArrayList<Int>()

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

    private fun answer(request: RecordedRequest): MockResponse {
        val path = request.url.encodedPath
        return when {
            path == "/api/sync" -> {
                answer(200, page())
            }

            path == LIST -> {
                asked += "$path?${request.url.encodedQuery}"
                answer(200, list(request))
            }

            path.startsWith(LIST) -> {
                asked += path
                if (request.method == "POST") decide(path.substringAfterLast("/"), request) else answer(200, path)
            }

            else -> {
                answer(404, """{"error":"not_found","message":""}""")
            }
        }
    }

    private fun answer(
        status: Int,
        body: String = "",
    ) = MockResponse
        .Builder()
        .code(status)
        .body(body)
        .build()

    private fun list(request: RecordedRequest): String {
        val query = request.url
        val isRefused = query.queryParameter("show") == "refused"
        val all = if (isRefused) refused else waiting
        val offset = query.queryParameter("offset")?.toInt() ?: 0
        val limit = checkNotNull(query.queryParameter("limit")).toInt()
        val files = all.drop(offset).take(limit)
        return """
            {"enabled":true,"waiting":${waiting.size},"refused":${refused.size},"hasMore":${all.size > offset + limit},
             "files":${files.map { file(it, isRefused) }},
             "batches":[{"id":"${id(BATCH)}","guestName":"Mia","createdAt":"$SENT","linkLabel":"Party",
                         "album":{"id":"${id(8)}","name":"Lake"}}]}
            """
    }

    private fun file(
        number: Int,
        isRefused: Boolean,
    ) = """
        {"id":"${id(number)}","batchId":"${id(BATCH)}","state":"ready","filename":"a.jpg","bytes":10,"sentAt":"$SENT",
         "refusedAt":${if (isRefused) "\"$SENT\"" else "null"},"deletedAt":"2027-02-22T10:00:00Z",
         "kind":"${if (number in videos) "video" else "image"}","width":400,"height":200,"durationMs":null,
         "takenAt":"2026-12-24T10:00:00","thumbhash":"3OcRJYB4d3h/iIeHeEh3eIhw+j3A",
         "duplicate":{"assetId":"${id(3)}","exact":true,"trashed":false}}
        """

    /** All or nothing, as the server does it. */
    private fun decide(
        what: String,
        request: RecordedRequest,
    ): MockResponse {
        val ids =
            Json
                .parseToJsonElement(request.body?.utf8().orEmpty())
                .jsonObject["fileIds"]
                ?.jsonArray
                .orEmpty()
        val numbers =
            ids.map {
                it.jsonPrimitive.content
                    .takeLast(12)
                    .toInt(16)
            }
        decided += numbers.size
        val from = if (what == "accept" || what == "refuse") waiting else refused
        if (!from.containsAll(numbers)) return answer(404, """{"error":"guest_file_not_found","message":""}""")
        from.removeAll(numbers.toSet())
        when (what) {
            "accept" -> return answer(200, """{"assetIds":[]}""")
            "refuse" -> refused += numbers
            "restore" -> waiting += numbers
        }
        return answer(204)
    }

    private fun test(block: suspend (Library) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, cache, ME, api, WritingPainter).use { withTimeout(20.seconds) { block(it) } }
        }

    private fun Guests.numbers(filter: GuestFilter = GuestFilter.WAITING) =
        list(filter).value.files?.map { it.id.takeLast(12).toInt(16) }

    private fun ids(numbers: Iterable<Int>) = numbers.map(::id)

    @Test
    fun `lists what a guest sent, with where it goes and what the user has already`() {
        waiting += listOf(1, 2)
        videos += 2
        test { library ->
            assertNull(
                "only the server knows",
                library.guests
                    .list(GuestFilter.WAITING)
                    .value.files,
            )
            library.guests.load(GuestFilter.WAITING)
            val (photo, video) =
                checkNotNull(
                    library.guests
                        .list(GuestFilter.WAITING)
                        .value.files,
                )
            val sent = Instant.parse(SENT).toEpochMilli()
            assertEquals(GuestBatch(id(BATCH), "Mia", sent, "Lake", "Party"), photo.batch)
            assertEquals(GuestFileState.READY, photo.state)
            assertEquals(GuestDuplicate(exact = true, trashed = false), photo.duplicate)
            assertEquals(2f, photo.ratio)
            assertEquals(listOf(false, true), listOf(photo.isVideo, video.isVideo))
            assertFalse(photo.isRefused)
        }
    }

    @Test
    fun `makes a timeline of them in their order`() {
        waiting += listOf(5, 1, 3)
        videos += 1
        test { library ->
            library.guests.load(GuestFilter.WAITING)
            val files =
                checkNotNull(
                    library.guests
                        .list(GuestFilter.WAITING)
                        .value.files,
                )
            val timeline = files.timeline()
            assertEquals(files.map(GuestFile::key), (0 until timeline.size).map(timeline::key))
            assertEquals(3, files.map(GuestFile::key).toSet().size)
            assertEquals(listOf(false, true, false), (0 until timeline.size).map(timeline::isVideo))
            assertArrayEquals(files[2].thumbhash, timeline.thumbhash(2))
            assertTrue(timeline.isRanked)
        }
        assertEquals("of nothing", 0, emptyList<GuestFile>().timeline().size)
    }

    @Test
    fun `reads more than one page, and what moved up into the page before only once`() {
        waiting += 1..1100
        instead = { request ->
            // Somebody else decides about the first ones after the first page.
            if (request.url.queryParameter("offset") == "500" && waiting.size == 1100) waiting.subList(0, 100).clear()
            null
        }
        test { library ->
            library.guests.load(GuestFilter.WAITING)
            assertEquals((1..500) + (601..1100), library.guests.numbers())
        }
    }

    @Test
    fun `decides about more than the server takes at once`() {
        waiting += 1..1201
        test { library ->
            library.guests.load(GuestFilter.WAITING)
            library.guests.accept(ids(1..1200))
            assertEquals(listOf(500, 500, 200), decided)
            assertEquals(listOf(1201), library.guests.numbers())
            assertEquals(listOf(1201), waiting)
        }
    }

    @Test
    fun `refused ones can be taken back or deleted for good`() {
        waiting += 1..3
        test { library ->
            val guests = library.guests
            guests.refuse(ids(1..3))
            guests.load(GuestFilter.REFUSED)
            assertEquals(listOf(1, 2, 3), guests.numbers(GuestFilter.REFUSED))
            assertTrue(checkNotNull(guests.list(GuestFilter.REFUSED).value.files).all(GuestFile::isRefused))
            guests.restore(ids(1..1))
            guests.delete(ids(2..2))
            assertEquals(listOf(3), guests.numbers(GuestFilter.REFUSED))
            assertEquals(listOf(1), waiting)
            assertEquals(listOf(3), refused)
        }
    }

    @Test
    fun `shows what the server has once somebody else decided first`() {
        waiting += 1..3
        test { library ->
            library.guests.load(GuestFilter.WAITING)
            waiting -= 2
            val failure =
                assertThrows(ApiException.Refused::class.java) {
                    runBlocking { library.guests.accept(ids(1..3)) }
                }
            assertEquals("guest_file_not_found", failure.code)
            assertEquals("all or nothing", listOf(1, 3), library.guests.numbers())
            assertTrue(
                library.guests
                    .list(GuestFilter.WAITING)
                    .value.isCurrent,
            )
        }
    }

    @Test
    fun `when the answer to a decision is lost, the server is asked what became of it`() {
        waiting += 1..2
        test { library ->
            library.guests.load(GuestFilter.WAITING)
            instead = { request ->
                if (request.method == "POST") {
                    answer(request)
                    MockResponse.Builder().onResponseStart(SocketEffect.CloseSocket()).build()
                } else {
                    null
                }
            }
            assertThrows(ApiException.Unreachable::class.java) {
                runBlocking { library.guests.refuse(ids(1..1)) }
            }
            assertEquals(listOf(2), library.guests.numbers())
            assertTrue(
                library.guests
                    .list(GuestFilter.WAITING)
                    .value.isCurrent,
            )
        }
    }

    @Test
    fun `without the server the list stays but is not to be decided about until it is back`() {
        waiting += 1..2
        test { library ->
            library.guests.load(GuestFilter.WAITING)
            instead = { MockResponse.Builder().onResponseStart(SocketEffect.CloseSocket()).build() }
            assertThrows(ApiException.Unreachable::class.java) {
                runBlocking { library.guests.accept(ids(1..1)) }
            }
            val list = library.guests.list(GuestFilter.WAITING)
            assertEquals(listOf(1, 2), library.guests.numbers())
            assertFalse(list.value.isCurrent)
            assertNotNull(list.value.failure)

            instead = { null }
            waiting -= 1
            whileShown(library) {
                library.refresh()
                list.first { it.isCurrent }
            }
            assertEquals(listOf(2), library.guests.numbers())
            assertNull(list.value.failure)
        }
    }

    /** Runs [block] while a page shows what waits. */
    private suspend fun whileShown(
        library: Library,
        block: suspend () -> Unit,
    ) = coroutineScope {
        val following = launch { library.guests.follow(GuestFilter.WAITING) }
        block()
        following.cancel()
    }

    @Test
    fun `a list asked for before a decision does not bring back what was decided`() {
        waiting += 1..2
        test { library ->
            library.guests.load(GuestFilter.WAITING)
            val arrived = CountDownLatch(1)
            val decision = CountDownLatch(1)
            instead = { request ->
                if (request.url.encodedPath == LIST && request.url.queryParameter("show") != null) {
                    val before = answer(request)
                    instead = { null }
                    arrived.countDown()
                    decision.await()
                    before
                } else {
                    null
                }
            }
            coroutineScope {
                val load = async(Dispatchers.IO) { library.guests.load(GuestFilter.WAITING) }
                withContext(Dispatchers.IO) { arrived.await() }
                library.guests.accept(ids(1..1))
                assertEquals(listOf(2), library.guests.numbers())
                decision.countDown()
                load.await()
            }
            assertEquals(listOf(2), library.guests.numbers())
        }
    }

    @Test
    fun `gets only the pictures the server made, also of a video`() {
        waiting += listOf(1, 2)
        videos += 2
        test { library ->
            library.guests.load(GuestFilter.WAITING)
            val video =
                checkNotNull(
                    library.guests
                        .list(GuestFilter.WAITING)
                        .value.files,
                ).last()
            assertTrue(video.isVideo)
            asked.clear()
            assertEquals("$LIST/${video.id}/thumbnail", library.guests.thumbnail(video.id)?.decodeToString())
            assertEquals("$LIST/${video.id}/preview", library.guests.preview(video.id)?.decodeToString())
            assertEquals(listOf("$LIST/${video.id}/thumbnail", "$LIST/${video.id}/preview"), asked)
            assertTrue("nothing is kept on the phone", cache.walk().none(File::isFile))
        }
    }

    @Test
    fun `a picture that is not there is none, and one that cannot be asked for fails`() {
        test { library ->
            instead = { answer(404, """{"error":"not_ready","message":""}""") }
            assertNull(library.guests.thumbnail(id(1)))
            instead = { MockResponse.Builder().onResponseStart(SocketEffect.CloseSocket()).build() }
            assertThrows(ApiException.Unreachable::class.java) {
                runBlocking { library.guests.preview(id(1)) }
            }
        }
    }

    @Test
    fun `counts with every sync what is to be decided about`() {
        waiting += 1..3
        refused += 9
        test { library ->
            assertNull(library.guests.summary.value)
            library.refresh()
            assertEquals(GuestSummary(enabled = true, waiting = 3, refused = 1), library.guests.summary.value)
        }
    }

    @Test
    fun `a server that knows no guests still syncs`() {
        instead = { request ->
            if (request.url.encodedPath == LIST) answer(404, """{"error":"not_found","message":""}""") else null
        }
        test { library ->
            library.refresh()
            assertTrue(library.status.value.complete)
            assertNull(library.status.value.problem)
            assertNull(library.guests.summary.value)
        }
    }

    private companion object {
        const val LIST = "/api/guest-files"
        const val SENT = "2026-12-24T10:00:00Z"
        const val BATCH = 0x7000
    }
}
