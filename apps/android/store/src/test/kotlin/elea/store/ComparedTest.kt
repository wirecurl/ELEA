package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import elea.media.CAMERA_FOLDER
import elea.media.Clock
import elea.media.FakePhone
import elea.media.MediaKind
import elea.media.hashed
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import mockwebserver3.SocketEffect
import okhttp3.OkHttpClient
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
import java.time.ZoneOffset
import java.util.concurrent.ConcurrentHashMap
import kotlin.time.Duration.Companion.seconds

/** The photos of a comparison, which come from the server, from an album of others or only from the phone. */
class ComparedTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val server = MockWebServer()
    private val answers = ConcurrentHashMap<String, MockResponse>()
    private lateinit var library: Library

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest) =
                    answers["${request.method} ${request.url.encodedPath}"]
                        ?: refusal(404, "not_found")
            }
        server.startOnLoopback()
        val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
        library = runBlocking { Library.open(folder.root, folder.newFolder(), ME, api, WritingPainter) }
    }

    @After
    fun stop() {
        library.close()
        server.close()
    }

    private fun answer(
        status: Int,
        body: String,
    ) = MockResponse(code = status, body = body)

    private fun refusal(
        status: Int,
        code: String,
    ) = answer(status, """{"error":"$code","message":""}""")

    private fun test(block: suspend () -> Unit) = runBlocking { withTimeout(20.seconds) { block() } }

    private suspend fun sync(
        assets: List<String> = emptyList(),
        entries: List<String> = emptyList(),
        tombstones: List<String> = emptyList(),
    ) {
        answers["GET /api/sync"] =
            answer(
                200,
                page(assets, listOf(library()), listOf(user()), albumAssets = entries, tombstones = tombstones),
            )
        library.refresh()
    }

    private suspend fun keys(view: TimelineView = TimelineView.LIBRARY) = library.timeline(view).first().keys()

    private fun Timeline.keys() = (0 until size).map(::key)

    private suspend fun compared(keys: List<Long>) = library.compared(keys).first()

    @Test
    fun `keeps the order it was asked for and shows each photo once`() =
        test {
            sync(List(4) { asset(it + 1, taken = "2024-05-0${it + 1}T12:00:00") })
            val asked = keys().let { listOf(it[2], it[0], it[3], it[0]) }

            val compared = compared(asked)

            assertEquals(asked.distinct(), compared.timeline.keys())
            assertTrue(compared.timeline.isRanked)
            assertEquals(emptyMap<Long, Long>(), compared.names)
            assertEquals(0, compared(emptyList()).timeline.size)
        }

    @Test
    fun `leaves out what is in the trash or gone, and shows what was only archived`() =
        test {
            sync(List(4) { asset(it + 1, taken = "2024-05-0${it + 1}T12:00:00") })
            val (fourth, third, second, first) = keys()
            sync(
                listOf(asset(2, trashedAt = "2024-06-02T00:00:00Z"), asset(3, archived = true)),
                tombstones = listOf(gone("asset", id(4))),
            )

            val compared = compared(listOf(first, second, third, fourth, Long.MAX_VALUE, Long.MIN_VALUE))

            assertEquals(listOf(first, third), compared.timeline.keys())
        }

    @Test
    fun `a photo of an album of others goes on as the user's own once it comes into their library`() =
        test {
            answers["GET /api/albums"] = answer(200, "[${told(9, count = 2)}]")
            answers["GET /api/albums/${id(9)}/assets"] = answer(200, items(seenItem(2), seenItem(3)))
            sync(listOf(asset(1)))
            val view = TimelineView.Album(id(9))
            library.reading(id(9)).first()
            val seen = keys(view)
            val own = keys().single()
            assertEquals(listOf(seen[1], own, seen[0]), compared(listOf(seen[1], own, seen[0])).timeline.keys())
            assertTrue(compared(seen).timeline.isOnlyInAlbum(1))

            sync(listOf(asset(2)))

            val compared = compared(seen)
            val arrived = keys().single { it != own }
            assertEquals(listOf(arrived, seen[1]), compared.timeline.keys())
            assertEquals(mapOf(seen[0] to arrived), compared.names)
        }

    @Test
    fun `a file that is only on the phone is there until it is deleted, or stands for its asset`() {
        val database = Database(folder.newFolder().resolve("library.sqlite"))
        val phone = Phone(database, MutableStateFlow(0L), {}, Clock(0)) { ZoneOffset.UTC }
        val media = FakePhone(Clock(0))
        val kept = media.add("kept.jpg", "kept".toByteArray())
        media.add("saved.jpg", "saved!".toByteArray())
        media.add("clip.mp4", "a clip".toByteArray() + 1, kind = MediaKind.VIDEO)

        fun update() = runBlocking { phone.update(media, setOf(CAMERA_FOLDER)) }

        fun timeline() = database.scan { readTimeline(it, TimelineView.LIBRARY) }

        fun compared(keys: List<Long>) = database.scan { readCompared(it, keys) }
        database.use {
            Mirror(database).apply(parsed(page(libraries = listOf(library()))), sync = 1)
            update()
            val keys = timeline().keys()
            assertEquals(keys, compared(keys).timeline.keys())
            assertTrue((0..2).all(compared(keys).timeline::isOnlyOnPhone))

            // Another phone has backed the same content up, which this one finds out by reading its file.
            val photo = asset(1, resources = listOf(resource(0x1001, sha256 = SAVED, size = 6)))
            Mirror(database).apply(parsed(page(assets = listOf(photo))), sync = 2)
            update()
            val names = compared(keys).names
            assertEquals(1, names.size)
            assertEquals(keys.map { names[it] ?: it }, compared(keys).timeline.keys())
            assertFalse(compared(names.values.toList()).timeline.isOnlyOnPhone(0))

            media.delete(kept)
            update()
            assertEquals(2, compared(keys).timeline.size)
        }
    }

    @Test
    fun `finds the photos around one in the order of the server, without those that are not here yet`() =
        test {
            sync(List(3) { asset(it + 1, taken = "2024-05-01T12:00:0$it") })
            val (third, second, first) = keys()
            val near = listOf(1, 2, 9, 3).map { """{"id":"${id(it)}","kind":"image"}""" }
            answers["GET /api/assets/${id(2)}/nearby"] = answer(200, near.toString())

            assertEquals(listOf(first, second, third), library.nearby(second))
        }

    @Test
    fun `tells a server that cannot look for similar photos from one that is not there and a photo that is gone`() =
        test {
            sync(listOf(asset(1)))
            val key = keys().single()
            assertNull(library.nearby(key))

            answers["GET /api/assets/${id(1)}/nearby"] = refusal(404, "asset_not_found")
            assertThrows(ApiException.Refused::class.java) { runBlocking { library.nearby(key) } }

            answers["GET /api/assets/${id(1)}/nearby"] =
                MockResponse.Builder().onResponseStart(SocketEffect.CloseSocket()).build()
            assertThrows(ApiException.Unreachable::class.java) { runBlocking { library.nearby(key) } }
        }

    private companion object {
        val SAVED = "saved!".byteInputStream().hashed { }.sha256
    }
}
