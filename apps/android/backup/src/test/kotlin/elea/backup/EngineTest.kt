package elea.backup

import elea.core.SessionState
import elea.media.Access
import elea.media.Clock
import elea.media.FakePhone
import elea.media.FileHash
import elea.media.MediaAccess
import elea.media.MediaKey
import elea.media.MediaKind
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import mockwebserver3.MockResponse
import mockwebserver3.RecordedRequest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.time.Duration.Companion.seconds

class EngineTest {
    private val clock = Clock()
    private val phone = FakePhone(clock)
    private val server = FakeServer()
    private var record = record(clock)
    private val settings = MutableStateFlow(BackupSettings(on = true))
    private val device = MutableStateFlow(DeviceState(Network.UNMETERED, charging = false, batterySaver = false))
    private lateinit var session: FakeSession
    private var mayReach = true
    private val over = CountDownLatch(1)

    @get:Rule
    val folder = TemporaryFolder()
    private val copies by lazy { Copies(folder.root.resolve("received")) }

    @Before
    fun start() {
        server.start()
        session = FakeSession(server)
    }

    @After
    fun stop() {
        server.stop()
        record.close()
    }

    private fun engine() =
        Engine(
            record,
            phone,
            copies,
            Scanner(phone, record),
            session.state,
            settings,
            device,
            clock,
            { mayReach },
            partSize = PART,
            sleep = { clock.millis += it.inWholeMilliseconds },
        )

    private fun handOver() {
        val account = session.state.value
        if (account is SessionState.SignedIn && record.device != account.device.id) {
            record.belongTo(account.me.id, account.device.id)
        }
    }

    private fun run(): Waiting? {
        handOver()
        return runBlocking { withTimeout(20.seconds) { engine().run() } }.also { over.countDown() }
    }

    /** Keeps the server from answering until the run is over, so only the run itself can have ended it. */
    private fun holdAnswer() {
        over.await(10, TimeUnit.SECONDS)
    }

    private fun state(key: MediaKey) = record.files(key.volume).single { it.key == key }

    private fun hashOf(key: MediaKey) = record.hashes(0).single { it.key == key }.sha256

    private fun RecordedRequest.uploads(name: String) =
        method == "POST" && url.encodedPath.endsWith("/uploads") && headers["Elea-Filename"] == name

    private fun big(seed: Int = 0) = ByteArray((3 * PART + 100).toInt()) { (it * 31 + seed).toByte() }

    @Test
    fun `uploads what is there and nothing in a second run`() {
        val photo = phone.add("a b ü.jpg")
        phone.add("clip.mp4", kind = MediaKind.VIDEO)
        phone.add("elsewhere.jpg", folder = "Pictures/WhatsApp/")

        assertNull(run())

        assertEquals(setOf("a%20b%20%C3%BC.jpg", "clip.mp4"), server.sent().toSet())
        val request = server.requests.single { it.uploads("a%20b%20%C3%BC.jpg") }
        assertEquals("photo", request.headers["Elea-Resource-Role"])
        assertEquals("?1", request.headers["Elea-Camera-Photo"])
        assertEquals("2023-11-14T22:13:20Z", request.headers["Elea-Created"])
        assertEquals(state(photo).localId, request.headers["Elea-Local-Id"])
        val file = state(photo)
        assertEquals(FileState.BACKED_UP, file.state)
        assertEquals(sha256("a b ü.jpg".encodeToByteArray()), file.sha256)
        assertEquals(server.assets.single { it.key.endsWith(file.localId) }.id, file.assetId)

        val asked = server.requests.size
        phone.opened.clear()
        assertNull(run())
        assertEquals("only that it is still there", asked + 1, server.requests.size)
        assertEquals(emptyList<MediaKey>(), phone.opened)
    }

    @Test
    fun `tells what it has read since a time`() {
        val first = phone.add("a.jpg")
        assertEquals(emptyList<FileHash>(), record.hashes(0))
        run()
        val read = record.hashes(0).single()
        assertEquals(first, read.key)
        assertEquals(sha256("a.jpg".encodeToByteArray()), read.sha256)
        assertEquals(5L to phone.modifiedSeconds(first), read.size to read.modifiedSeconds)

        clock.millis += 60_000
        val second = phone.add("b.jpg")
        run()
        assertEquals(listOf(second), record.hashes(read.readAtMillis + 1).map { it.key })
        assertEquals(2, record.hashes(read.readAtMillis).size)
    }

    @Test
    fun `sends nothing the server has under another id`() {
        val key = phone.add("a.jpg")
        run()
        record = record(clock)

        assertNull(run())

        assertEquals(listOf("a.jpg"), server.sent())
        assertEquals(FileState.BACKED_UP, state(key).state)
        assertNull(state(key).assetId)
    }

    @Test
    fun `asks for nothing when files go from the phone, and does not send them again when they come back`() {
        val key = phone.add("a.jpg")
        phone.add("b.jpg")
        run()
        val asked = server.requests.size

        phone.delete(key)
        assertNull(run())
        assertEquals("nothing is told of what is gone", asked + 1, server.requests.size)
        assertEquals(BackupReport(waiting = 0, failed = 0, leftOut = 0), server.reports.last())

        phone.add("a.jpg")
        assertNull(run())
        assertEquals(FileState.BACKED_UP, state(phone.key("a.jpg")).state)
        assertEquals(listOf("a.jpg", "b.jpg"), server.sent().sorted())
    }

    @Test
    fun `sends the newest first, and a new photo before the rest of the backlog`() {
        repeat(5) { phone.add("old$it.jpg", addedSeconds = 1000L + it) }
        server.instead = { request ->
            if (request.uploads("old3.jpg")) phone.add("new.jpg")
            null
        }

        run()

        assertEquals(listOf("old4.jpg", "old3.jpg", "new.jpg", "old2.jpg", "old1.jpg", "old0.jpg"), server.sent())
    }

    @Test
    fun `a large file goes up in parts, and a new photo in between`() {
        val video = phone.add("long.mp4", big(), MediaKind.VIDEO, addedSeconds = 1000)
        var parts = 0
        server.instead = { request ->
            if (request.method == "PATCH" && ++parts == 2) phone.add("new.jpg")
            null
        }

        assertNull(run())

        assertEquals(listOf("long.mp4", "new.jpg"), server.sent())
        assertEquals("the video's upload went on where it was", 4, parts)
        assertEquals(sha256(big()), state(video).sha256)
        assertTrue(sha256(big()) in server.shas())
    }

    @Test
    fun `goes on where a lost connection left a large file`() {
        phone.add("long.mp4", big(), MediaKind.VIDEO)
        var parts = 0
        server.instead = { request ->
            if (request.method == "PATCH" && ++parts == 3) FakeServer.HANG_UP else null
        }

        assertNull(run())

        assertEquals(1, server.sent().size)
        assertEquals(listOf(sha256(big())), server.shas())
    }

    @Test
    fun `a new process goes on where the last one died`() {
        val video = phone.add("long.mp4", big(), MediaKind.VIDEO)
        handOver()
        val engine = engine()
        runBlocking {
            val running = launch(kotlinx.coroutines.Dispatchers.IO) { engine.run() }
            server.instead = { request ->
                if (request.method == "PATCH" && request.headers["Upload-Offset"] != "0") {
                    running.cancel()
                }
                null
            }
            running.join()
        }
        assertEquals(FileState.PENDING, state(video).state)
        val before = server.requests.count { it.method == "PATCH" }
        server.instead = { null }

        assertNull(run())

        assertEquals(1, server.sent().size)
        assertTrue(server.requests.count { it.method == "PATCH" } - before < 4)
        assertEquals(listOf(sha256(big())), server.shas())
        assertEquals(FileState.BACKED_UP, state(video).state)
    }

    @Test
    fun `a lost answer to the last part is asked for again, not the file sent again`() {
        phone.add("long.mp4", big(), MediaKind.VIDEO)
        run()
        val upload = server.uploads.entries.single()
        record.close()
        record = record(clock)
        Scanner(phone, record).scan(settings.value)
        record.belongTo("user", "device")
        record.begun(record.next(setOf(MediaKind.VIDEO), 1).single(), upload.key)
        server.assets.clear()

        assertNull(run())

        val last = server.requests.last { it.method == "PATCH" }
        assertEquals("0", last.headers["Content-Length"])
        assertEquals(big().size.toString(), last.headers["Upload-Offset"])
        assertEquals(1, server.sent().size)
    }

    @Test
    fun `begins again when the server no longer has the upload`() {
        phone.add("long.mp4", big(), MediaKind.VIDEO)
        Scanner(phone, record).scan(settings.value)
        record.belongTo("user", "device")
        record.begun(record.next(setOf(MediaKind.VIDEO), 1).single(), "00000000-0000-0000-0000-000000000000")

        assertNull(run())

        assertEquals(listOf(sha256(big())), server.shas())
    }

    @Test
    fun `a file that changes between hash and upload does not arrive half old`() {
        for ((name, bytes) in listOf("small.jpg" to "one".encodeToByteArray(), "large.jpg" to big())) {
            val key = phone.add(name, bytes)
            val edited = bytes.reversedArray()
            var opened = 0
            phone.onOpen = {
                // The second time it is read for the upload; the change comes too late for this stream to see it.
                if (it == key && ++opened == 1) phone.change(key, edited, modifiedSeconds = clock.millis / 1000 + 5)
            }

            assertNull(run())

            assertEquals(sha256(edited), state(key).sha256)
            assertEquals(FileState.BACKED_UP, state(key).state)
            assertTrue(sha256(bytes) !in server.shas())
        }
    }

    @Test
    fun `an edit joins its original as an edit`() {
        val key = phone.add("a.jpg", "one".encodeToByteArray())
        run()
        val localId = state(key).localId
        for (edit in listOf("two", "three")) {
            clock.millis += 60_000
            phone.change(key, edit.encodeToByteArray(), modifiedSeconds = clock.millis / 1000)
            assertNull(run())
        }

        assertEquals(localId, state(key).localId)
        val asset = server.assets.single()
        assertEquals(listOf("photo", "fullSizePhoto", "fullSizePhoto"), asset.resources.map { it.role })
        assertEquals(sha256("three".encodeToByteArray()), state(key).sha256)
    }

    @Test
    fun `an edit whose original the server does not know by its id stands as an original`() {
        val key = phone.add("a.jpg", "one".encodeToByteArray())
        run()
        server.assets.clear()
        clock.millis += 60_000
        phone.change(key, "two".encodeToByteArray(), modifiedSeconds = clock.millis / 1000)

        run()

        assertEquals(
            "photo",
            server.assets
                .single()
                .resources
                .single()
                .role,
        )
    }

    @Test
    fun `a rename or a move uploads nothing`() {
        val key = phone.add("a.jpg")
        run()
        clock.millis += 60_000
        phone.change(key, name = "b.jpg")
        run()
        phone.change(key, folder = "Pictures/Trip/")
        run()

        assertEquals(1, server.sent().size)
        assertEquals(FileState.BACKED_UP, state(key).state)
    }

    @Test
    fun `a file deleted before its turn leaves the queue, one backed up stays on the server`() {
        val kept = phone.add("kept.jpg")
        run()
        phone.delete(kept)
        val gone = phone.add("gone.jpg")
        phone.onOpen = {
            phone.onOpen = {}
            phone.delete(gone)
        }
        phone.add("other.jpg", addedSeconds = 1000)

        assertNull(run())

        assertEquals(0, record.left().all)
        assertEquals(
            1,
            server.assets.count { asset ->
                asset.resources.any { it.sha256 == sha256("kept.jpg".encodeToByteArray()) }
            },
        )
        assertTrue("DELETE" !in server.requests.map { it.method })
    }

    @Test
    fun `what the server refuses for good is not sent again until the user asks`() {
        val key = phone.add("strange.jpg")
        phone.add("fine.jpg", addedSeconds = 1000)
        server.instead = { if (it.uploads("strange.jpg")) FakeServer.error(415, "unsupported_media") else null }

        assertNull(run())
        run()

        assertEquals(listOf("strange.jpg", "fine.jpg"), server.sent())
        assertEquals(listOf("strange.jpg" to "unsupported_media"), record.failed().map { it.name to it.reason })
        assertEquals(FileState.FAILED, state(key).state)

        server.instead = { null }
        record.retry(key)
        assertNull(run())
        assertEquals(FileState.BACKED_UP, state(key).state)
        assertEquals(emptyList<FailedFile>(), record.failed())
    }

    @Test
    fun `what was deleted for good on the server is left out until the user asks`() {
        val key = phone.add("deleted.jpg")
        val other = phone.add("also deleted.jpg")
        phone.add("fine.jpg", addedSeconds = 1000)
        server.deleted += listOf("deleted.jpg", "also deleted.jpg").map { sha256(it.encodeToByteArray()) }

        assertNull(run())
        assertNull(run())

        assertEquals(listOf("fine.jpg"), server.sent())
        assertEquals(setOf("deleted"), record.failed().map { it.reason }.toSet())
        assertEquals(2, record.deletedCount())
        assertEquals(FileState.FAILED, state(key).state)
        assertNull("nobody may take it for safe", state(key).sha256)

        record.retry(key)
        assertNull(run())
        assertEquals(FileState.BACKED_UP, state(key).state)
        assertEquals(FileState.FAILED, state(other).state)

        server.assets.clear()
        server.deleted += sha256("deleted.jpg".encodeToByteArray())
        session.signIn("another")
        assertNull(run())
        assertEquals("the wish held for one upload", FileState.FAILED, state(key).state)

        record.retry(null)
        assertNull(run())
        assertEquals(emptyList<FailedFile>(), record.failed())
    }

    @Test
    fun `reports what is left at the start and the end, and what is refused apart from what was deleted`() {
        phone.add("fine.jpg")
        phone.add("strange.jpg")
        phone.add("deleted.jpg")
        server.deleted += sha256("deleted.jpg".encodeToByteArray())
        server.instead = { if (it.uploads("strange.jpg")) FakeServer.error(415, "unsupported_media") else null }

        assertNull(run())
        assertNull(run())

        val done = BackupReport(waiting = 0, failed = 1, leftOut = 1)
        assertEquals(listOf(BackupReport(waiting = 3, failed = 0, leftOut = 0), done, done), server.reports)
    }

    @Test
    fun `backs up again what the user had forgotten in the web app`() {
        val key = phone.add("deleted.jpg")
        server.deleted += sha256("deleted.jpg".encodeToByteArray())
        assertNull(run())
        assertEquals(FileState.FAILED, state(key).state)

        server.deleted.clear()
        server.forgottenAt = "2026-12-23T10:00:00Z"
        assertNull(run())
        assertEquals(FileState.BACKED_UP, state(key).state)

        server.assets.clear()
        server.deleted += sha256("deleted.jpg".encodeToByteArray())
        session.signIn("another")
        assertNull(run())
        assertNull(run())
        assertEquals("only once for each time", FileState.FAILED, state(key).state)
    }

    @Test
    fun `a report that fails holds nothing up`() {
        val key = phone.add("a.jpg")
        server.instead = { if (it.method == "PUT") FakeServer.error(404, "not_found") else null }

        assertNull(run())

        assertEquals(FileState.BACKED_UP, state(key).state)
    }

    @Test
    fun `asking for a file the server refused is no wish to bring a deleted one back`() {
        val key = phone.add("strange.jpg")
        server.instead = { if (it.uploads("strange.jpg")) FakeServer.error(415, "unsupported_media") else null }
        assertNull(run())

        server.deleted += sha256("strange.jpg".encodeToByteArray())
        record.retry(key)
        assertNull(run())

        assertEquals("deleted", record.failed().single().reason)
    }

    @Test
    fun `a proxy's own limit counts as a refusal`() {
        phone.add("big.jpg")
        server.instead = { if (it.uploads("big.jpg")) FakeServer.json(413, "<html>too large</html>") else null }

        assertNull(run())

        assertEquals("http_413", record.failed().single().reason)
    }

    @Test
    fun `a file the server fails on rests while the others go on`() {
        val bad = phone.add("bad.jpg")
        val good = phone.add("good.jpg", addedSeconds = 1000)
        server.instead = { if (it.uploads("bad.jpg")) FakeServer.error(500, "internal") else null }
        repeat(3) { Scanner(phone, record).scan(settings.value) }
        record.belongTo("user", "device")
        repeat(3) { record.defer(record.next(setOf(MediaKind.PHOTO), 1).single { it.key == bad }, 0) }

        assertEquals(Waiting.SERVER, run())

        assertEquals(FileState.PENDING, state(bad).state)
        assertEquals(FileState.BACKED_UP, state(good).state)
        assertTrue((record.nextDueMillis(setOf(MediaKind.PHOTO)) ?: 0) > clock.millis)
        clock.millis += 24 * 3_600_000
        server.instead = { null }
        assertNull(run())
    }

    @Test
    fun `a server that is away ends the run, longer each time, without blaming a file`() {
        phone.add("a.jpg")
        server.instead = { FakeServer.HANG_UP }

        assertEquals(Waiting.SERVER, run())
        val first = record.lastRun
        assertEquals(1, first.failures)
        assertEquals(null, first.succeededMillis)
        assertEquals(Waiting.SERVER, run())
        assertTrue(record.lastRun.retryMillis > first.retryMillis)
        assertEquals(1, record.next(setOf(MediaKind.PHOTO), 1).size)

        server.instead = { null }
        assertNull(run())
        assertEquals(0, record.lastRun.failures)
        assertEquals(clock.millis, record.lastRun.succeededMillis)
    }

    @Test
    fun `a page that is not from the server counts as away`() {
        phone.add("a.jpg")
        server.instead = { FakeServer.json(403, "<html>Sign in to the guest Wi-Fi</html>") }

        assertEquals(Waiting.SERVER, run())

        assertEquals(1, record.left().all)
    }

    @Test
    fun `waits for a server without space and keeps the file`() {
        val key = phone.add("a.jpg")
        server.instead = {
            if (it.uploads("a.jpg")) {
                MockResponse
                    .Builder()
                    .code(507)
                    .addHeader("Retry-After", 600)
                    .body("""{"error":"insufficient_storage","message":"full"}""")
                    .build()
            } else {
                null
            }
        }
        assertEquals(Waiting.SERVER, run())
        assertEquals(FileState.PENDING, state(key).state)
        assertEquals(clock.millis + 600_000, record.lastRun.quietMillis)
        val asked = server.requests.size
        assertEquals(Waiting.SERVER, run())
        assertEquals(asked, server.requests.size)

        server.instead = { null }
        clock.millis += 600_000
        assertNull(run())
        assertEquals(FileState.BACKED_UP, state(key).state)
    }

    @Test
    fun `leaves the server alone for as long as it asks`() {
        phone.add("a.jpg")
        server.instead = {
            MockResponse
                .Builder()
                .code(429)
                .addHeader("Retry-After", 7200)
                .body("""{"error":"too_many_attempts","message":"slow down"}""")
                .build()
        }
        assertEquals(Waiting.SERVER, run())
        assertEquals(1, server.requests.size)

        server.instead = { null }
        clock.millis += 7_100_000
        assertEquals(Waiting.SERVER, run())
        assertEquals(1, server.requests.size)
        clock.millis += 200_000
        assertNull(run())
    }

    @Test
    fun `a refused token stops everything until the next sign-in, which starts over by hash`() {
        phone.add("a.jpg")
        run()
        phone.add("b.jpg")
        server.instead = { FakeServer.error(401, "unauthenticated") }

        assertEquals(Waiting.SIGNED_OUT, run())
        assertTrue(session.state.value is SessionState.Expired)
        val asked = server.requests.size
        assertEquals(Waiting.SIGNED_OUT, run())
        assertEquals(asked, server.requests.size)

        server.instead = { null }
        phone.opened.clear()
        session.signIn("another")
        assertNull(run())
        assertEquals(listOf("a.jpg", "b.jpg"), server.sent())
        assertEquals("only the new file is read", setOf(phone.key("b.jpg")), phone.opened.toSet())
    }

    @Test
    fun `a proxy's 401 is no word of the server about the sign-in`() {
        phone.add("a.jpg")
        server.instead = { MockResponse(401, body = "<h1>Unauthorized</h1>") }

        assertEquals(Waiting.SERVER, run())
        assertTrue(session.state.value is SessionState.SignedIn)
    }

    @Test
    fun `the record of another sign-in is left alone`() {
        phone.add("a.jpg")
        record.belongTo("someone", "elsewhere")

        assertEquals(Waiting.TURN, runBlocking { engine().run() })

        assertEquals(0, server.requests.size)
        assertEquals(0, record.left().all)
    }

    @Test
    fun `a server on a local network that is closed to the app is not even tried`() {
        phone.add("a.jpg")
        mayReach = false
        assertEquals(Waiting.LOCAL_NETWORK, run())
        assertEquals(0, server.requests.size)

        mayReach = true
        assertNull(run())
    }

    @Test
    fun `nobody signed in waits without a word to the server`() {
        phone.add("a.jpg")
        session.state.value = SessionState.SignedOut

        assertEquals(Waiting.SIGNED_OUT, run())
        assertEquals(0, server.requests.size)
    }

    @Test
    fun `off means off`() {
        phone.add("a.jpg")
        settings.value = BackupSettings(on = false)

        assertNull(run())
        assertEquals(0, server.requests.size)
        assertEquals(emptyList<MediaKey>(), phone.opened)
    }

    @Test
    fun `sends only what may go over mobile data`() {
        phone.add("a.jpg")
        phone.add("clip.mp4", kind = MediaKind.VIDEO)
        device.value = device.value.copy(network = Network.MOBILE)

        assertEquals(Waiting.WIFI, run())
        assertEquals(emptyList<String>(), server.sent())
        assertEquals("the user sees that they wait", 2, server.reports.single().waiting)
        settings.value = settings.value.copy(photosOverMobile = true)
        assertEquals(Waiting.WIFI, run())
        assertEquals(listOf("a.jpg"), server.sent())
    }

    @Test
    fun `stops within a file when the conditions end`() {
        phone.add("long.mp4", big(), MediaKind.VIDEO)
        server.instead = { request ->
            if (request.method == "PATCH" && request.headers["Upload-Offset"] != "0") {
                device.value = device.value.copy(network = Network.MOBILE)
                holdAnswer()
            }
            null
        }

        assertEquals(Waiting.WIFI, run())
        assertEquals(0, server.assets.size)

        server.instead = { null }
        device.value = device.value.copy(network = Network.UNMETERED)
        assertNull(run())
        assertEquals(1, server.sent().size)
    }

    @Test
    fun `signing out in the app stops within a file`() {
        phone.add("long.mp4", big(), MediaKind.VIDEO)
        server.instead = { request ->
            if (request.method == "PATCH") {
                session.state.value = SessionState.SignedOut
                holdAnswer()
            }
            null
        }

        assertEquals(Waiting.TURN, run())
        assertEquals(1, server.requests.count { it.method == "PATCH" })
    }

    @Test
    fun `a sign-in that expires within a file is told as such`() {
        phone.add("long.mp4", big(), MediaKind.VIDEO)
        server.instead = { request ->
            if (request.method == "PATCH") {
                val before = session.state.value as SessionState.SignedIn // Signed in at the start.
                session.state.value = SessionState.Expired(before.api.server, before.me)
                holdAnswer()
            }
            null
        }

        assertEquals(Waiting.SIGNED_OUT, run())
    }

    @Test
    fun `without the position nothing goes up unless the user accepts it, and is made good later`() {
        val key = phone.add("G.jpg", "GPS and pixels".encodeToByteArray())
        phone.add("plain.jpg", "pixels".encodeToByteArray())
        phone.access = phone.access.copy(locations = false)

        assertEquals(Waiting.LOCATION_ACCESS, run())
        assertEquals(0, server.requests.size)

        settings.value = settings.value.copy(withoutLocations = true)
        assertNull(run())
        assertEquals(sha256(FakePhone.blanked("GPS and pixels".encodeToByteArray())), state(key).sha256)

        phone.access = phone.access.copy(locations = true)
        record.redoStripped()
        assertEquals("still the picture the server has", state(key).sha256, hashOf(key))
        assertNull(run())
        assertEquals(sha256("GPS and pixels".encodeToByteArray()), hashOf(key))
        assertEquals(sha256("GPS and pixels".encodeToByteArray()), state(key).sha256)
        assertEquals(
            "the original is no edit",
            listOf("photo", "photo"),
            server.assets
                .single { it.resources.size == 2 }
                .resources
                .map { it.role },
        )
        assertEquals(3, server.sent().size)

        phone.opened.clear()
        run()
        assertEquals(emptyList<MediaKey>(), phone.opened)
    }

    @Test
    fun `without any access it says so`() {
        phone.access = MediaAccess(Access.NONE, Access.NONE, locations = false)

        assertEquals(Waiting.MEDIA_ACCESS, run())
    }

    @Test
    fun `keeps the upload's address below a proxy's path`() {
        session.signIn(path = "/photos/")
        phone.add("long.mp4", big(), MediaKind.VIDEO)

        assertNull(run())

        assertTrue(server.requests.all { it.url.encodedPath.startsWith("/photos/api/") })
        assertEquals(1, server.assets.size)
    }

    @Test
    fun `takes no address from the server that is not an upload's`() {
        phone.add("long.mp4", big(), MediaKind.VIDEO)
        server.instead = { request ->
            if (request.method != "POST" || request.headers["Upload-Complete"] == null) {
                null
            } else {
                MockResponse
                    .Builder()
                    .code(201)
                    .addHeader("Location", "https://example.com/../../me?x=1")
                    .build()
            }
        }

        assertEquals(Waiting.SERVER, run())
        assertEquals(0, server.requests.count { it.method == "PATCH" })
    }

    @Test
    fun `shows the file on its way`() =
        runBlocking {
            phone.add("a.jpg")
            handOver()
            val engine = engine()
            val seen = launch { engine.transfer.first { it?.name == "a.jpg" } }

            engine.run()

            withTimeout(5.seconds) { seen.join() }
            seen.cancelAndJoin()
            assertNull(engine.transfer.value)
            assertNotEquals(true, engine.running.value)
        }

    private companion object {
        const val PART = 100_000L
    }
}
