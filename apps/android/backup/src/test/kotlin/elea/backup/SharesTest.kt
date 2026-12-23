package elea.backup

import androidx.sqlite.driver.bundled.BundledSQLiteDriver
import androidx.sqlite.execSQL
import elea.backup.FakeServer.Companion.bytes
import elea.core.SessionState
import elea.media.Access
import elea.media.Clock
import elea.media.FakePhone
import elea.media.MediaAccess
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.PRIMARY
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.CoroutineStart
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mockwebserver3.RecordedRequest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.ByteArrayInputStream
import java.io.IOException
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.seconds

class SharesTest {
    @get:Rule
    val folder = TemporaryFolder()
    private val directory by lazy { folder.root.resolve("received") }
    private val clock = Clock()
    private val phone = FakePhone(clock)
    private val server = FakeServer()
    private val record = record(clock)
    private val device = MutableStateFlow(DeviceState(Network.UNMETERED, charging = false, batterySaver = false))
    private val jobs = FakeJobs()
    private val told = CopyOnWriteArrayList<Waiting?>()
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
    private lateinit var session: FakeSession
    private lateinit var backup: Backup

    @Before
    fun start() {
        server.start()
        session = FakeSession(server)
        backup = backup()
        waiting { until { record.device == "device" } }
    }

    @After
    fun stop() {
        scope.cancel()
        server.stop()
    }

    private fun backup() =
        Backup(record, phone, Copies(directory), device, session.state, jobs, { told += it }, scope, now = clock)

    private fun <T> waiting(block: suspend () -> T): T = runBlocking { withTimeout(10.seconds) { block() } }

    private suspend fun until(condition: () -> Boolean) {
        while (!condition()) delay(5)
    }

    private fun copy(text: String) =
        waiting { (backup.take("$text.jpg") { jpeg(text).inputStream() } as Taken.Copied).file }

    private fun share(
        vararg texts: String,
        target: ShareTarget = ShareTarget(),
    ) = waiting { backup.send(texts.map(::copy), target) }

    private fun job() =
        waiting {
            val end = backup.run(Occasion.LEFT)
            backup.finished(Occasion.LEFT, end)
            end
        }

    private fun turnOn() {
        backup.change { it.copy(on = true) }
        waiting { jobs.asked.first { Occasion.ROUTINE in it } }
    }

    /** When the first shared file may be tried again. */
    private fun due() = record.nextDueMillis(MediaKind.entries.toSet(), Lane.SHARED)

    private fun copies() = directory.list().orEmpty().toList()

    private fun uploads() = server.requests.filter { it.method == "POST" && it.url.encodedPath == "/api/uploads" }

    /** The changes asked of the server: the target of a move, or a command as its type and album. */
    private fun changes(): List<String> =
        server.requests.mapNotNull {
            when (it.url.encodedPath) {
                "/api/assets/move" -> "move to ${it.json()["target"]?.jsonPrimitive?.content}"
                "/api/commands" -> it.command()
                else -> null
            }
        }

    private fun RecordedRequest.json() = Json.parseToJsonElement(bytes().decodeToString()).jsonObject

    private fun RecordedRequest.command() =
        json().getValue("command").jsonObject.let { command ->
            listOf("type", "albumId", "name").mapNotNull { command[it]?.jsonPrimitive?.content }.joinToString(" ")
        }

    @Test
    fun `sends what was shared with the backup off, and nothing else`() {
        phone.add("mine.jpg")

        assertTrue(share("a", "b"))

        assertEquals("they are seen on their way", 1, jobs.transfers.size)
        assertEquals(setOf(Occasion.LEFT), jobs.asked.value.keys)
        assertEquals(2, waiting { backup.status.first { it.sharedLeft == 2 } }.photosLeft)
        assertNull(job())
        assertEquals(setOf("a.jpg", "b.jpg"), server.sent().toSet())
        assertEquals(sha256(jpeg("a")), server.shas().first { it == sha256(jpeg("a")) })
        assertEquals(setOf("personal"), uploads().map { it.headers["Elea-Library"] }.toSet())
        assertEquals("a personal file needs nothing more", emptyList<String>(), changes())
        assertEquals("the copies are gone", emptyList<String>(), copies())
        assertEquals(emptySet<String>(), record.sharedIds())
        assertTrue(jobs.asked.value.isEmpty())
        assertNull("the backup has done nothing", record.lastRun.succeededMillis)
        assertEquals("nor looked for anything", 0, record.left().all)
        assertEquals("nor said anything", emptyList<BackupReport>(), server.reports)
    }

    @Test
    fun `goes up although the user deleted the same file for good`() {
        server.deleted += sha256(jpeg("a"))
        share("a")

        assertNull(job())

        assertEquals(listOf("a.jpg"), server.sent())
        assertEquals(emptySet<String>(), server.deleted)
    }

    @Test
    fun `puts them into the shared library and the albums chosen`() {
        share("a", target = ShareTarget(toShared = true, listOf(TargetAlbum("old"), TargetAlbum("new", "Sommer"))))

        assertNull(job())

        assertEquals("shared", uploads().single().headers["Elea-Library"])
        assertEquals(
            listOf("move to shared", "addToAlbum old", "createAlbum new Sommer", "addToAlbum new"),
            changes(),
        )
        assertTrue(
            server.assets.single().id in
                server.requests
                    .last()
                    .bytes()
                    .decodeToString(),
        )
    }

    @Test
    fun `an album that is there or gone by now is no trouble`() {
        server.instead = { request ->
            when (request.takeIf { it.url.encodedPath == "/api/commands" }?.command()) {
                null -> null
                "createAlbum new Sommer" -> FakeServer.error(409, "album_exists")
                else -> FakeServer.error(404, "album_not_found")
            }
        }
        share("a", target = ShareTarget(albums = listOf(TargetAlbum("new", "Sommer"), TargetAlbum("gone"))))

        assertNull(job())

        assertEquals(3, changes().size)
        assertEquals(emptyList<String>(), copies())
    }

    @Test
    fun `goes on after the upload where the connection broke`() {
        server.instead = { if (it.url.encodedPath == "/api/commands") FakeServer.HANG_UP else null }
        share("a", target = ShareTarget(albums = listOf(TargetAlbum("old"))))
        waiting {
            val run = scope.launch { backup.run(Occasion.LEFT) }
            until { (due() ?: 0) > 0 }
            run.cancelAndJoin()
        }
        assertEquals("the copy stays until all is done", 1, copies().size)

        server.instead = { null }
        backup.opened()
        waiting { until { due() == 0L } }
        assertNull(job())

        assertEquals("the file went up once", 1, uploads().size)
        assertEquals("addToAlbum old", changes().last())
        assertEquals(emptyList<String>(), copies())
    }

    @Test
    fun `waits for the network the user allows`() {
        device.value = device.value.copy(network = Network.MOBILE)
        share("a")

        assertEquals(Waiting.WIFI, job())

        assertEquals(Waiting.WIFI, waiting { backup.status.first { !it.running && it.waiting != null } }.waiting)
        assertEquals(emptyList<String>(), server.sent())
        assertEquals(
            false,
            jobs.asked.value[Occasion.LEFT]
                ?.conditions
                ?.overMobile,
        )
        assertEquals(1, copies().size)
    }

    @Test
    fun `goes up although the backup may not read the phone's photos`() {
        phone.access = MediaAccess(Access.NONE, Access.NONE, locations = false)
        turnOn()
        share("a")
        assertEquals("not for the backup", 1, jobs.transfers.size)

        assertEquals(Waiting.MEDIA_ACCESS, job())

        assertEquals(listOf("a.jpg"), server.sent())
        assertEquals(setOf(Occasion.ROUTINE), jobs.asked.value.keys)
    }

    @Test
    fun `goes up before the backup's own files, whatever the volumes`() {
        phone.add("mine.jpg", volume = "card")
        phone.mounted = listOf(PRIMARY, "card")
        turnOn()
        share("a")
        phone.mounted = listOf(PRIMARY)

        assertNull(job())

        assertEquals(listOf("a.jpg"), server.sent())
        assertEquals("no item of the phone", emptyList<MediaKey>(), waiting { backup.hashes(0) }.map { it.key })
    }

    @Test
    fun `a file the server refuses stays until the user tries again or gives it up`() {
        server.instead = { if (it.url.encodedPath == "/api/uploads") FakeServer.error(403, "not_a_member") else null }
        share("a", "b", target = ShareTarget(toShared = true))
        assertNull(job())

        val failed = waiting { backup.failed.first { it.size == 2 } }
        assertTrue(failed.all { it.isShared && it.reason == "not_a_member" })
        assertEquals(2, copies().size)

        server.instead = { null }
        backup.discard(failed.single { it.name == "a.jpg" }.key)
        waiting { until { copies().size == 1 } }
        backup.retry()
        waiting { until { record.left(Lane.SHARED).all == 1 } }
        assertNull(job())
        assertEquals("b.jpg", server.sent().last())
        assertEquals(1, server.assets.size)
        assertEquals(emptyList<FailedFile>(), waiting { backup.failed.first() })
    }

    @Test
    fun `a damaged copy never arrives`() {
        share("a")
        directory
            .listFiles()
            .orEmpty()
            .single()
            .writeBytes(jpeg("b"))

        assertNull(job())

        assertEquals(emptyList<String>(), server.shas())
        assertEquals(UNREADABLE, waiting { backup.failed.first { it.isNotEmpty() } }.single().reason)
    }

    @Test
    fun `turning the backup off leaves what was shared on its way`() {
        phone.add("mine.jpg")
        turnOn()
        share("a")
        backup.change { it.copy(on = false) }
        waiting { jobs.asked.first { Occasion.ROUTINE !in it } }

        assertNull(job())

        assertEquals(listOf("a.jpg"), server.sent())
    }

    @Test
    fun `signing out takes the copies along`() {
        val kept = copy("late")
        share("a")
        session.state.value = SessionState.SignedOut

        waiting { until { copies().isEmpty() } }
        assertEquals(emptySet<String>(), record.sharedIds())
        assertFalse("nobody is there to send it for", waiting { backup.send(listOf(kept), ShareTarget()) })
        assertTrue(jobs.asked.value.isEmpty())
    }

    @Test
    fun `a new process deletes the copies nobody sent and keeps the others`() {
        share("a")
        val left = copy("never sent")
        val dropped = copy("dropped")
        backup.drop(listOf(dropped))
        waiting { until { copies().size == 2 } }

        backup = backup()

        waiting { until { left.id !in copies() } }
        assertEquals(record.sharedIds().toList(), copies())
        assertNull(job())
        assertEquals(listOf("a.jpg"), server.sent())
    }

    @Test
    fun `says when the other app does not let it read`() {
        assertEquals(Taken.Refused.UNREADABLE, waiting { backup.take("a.jpg") { throw IOException("no") } })
    }

    @Test
    fun `keeps the record of an earlier version`() {
        val path = folder.root.resolve("backup.db").path
        BundledSQLiteDriver().open(path).use { old ->
            VERSION_1.forEach(old::execSQL)
            old.execSQL("INSERT INTO meta VALUES ('user', 'user'), ('device', 'device')")
            old.execSQL("INSERT INTO volumes VALUES ('$PRIMARY', '1', 5, 'x', 1)")
            old.execSQL(
                "INSERT INTO files (volume, media_id, local_id, kind, folder, name, size, modified, created, " +
                    "arrived, generation, present, sha256, uploaded) VALUES ('$PRIMARY', 7, 'id', 'PHOTO', '', " +
                    "'a.jpg', 1, 1, 1, 1, 1, 1, 'hash', 'hash')",
            )
            old.execSQL("PRAGMA user_version = 1")
        }

        repeat(2) { opened ->
            record(clock, path).use { record ->
                assertEquals("user", record.user)
                assertEquals(FileState.BACKED_UP, record.files(PRIMARY).single().state)
                assertEquals(opened, record.sharedIds().size)
                if (opened == 0) record.share(listOf(copy("a")), ShareTarget(toShared = true))
                val row = record.next(MediaKind.entries.toSet(), 9, Lane.ALL).single()
                assertEquals(ShareTarget(toShared = true), record.share(row)?.target)
            }
        }
    }

    private companion object {
        /** As it shipped. */
        val VERSION_1 =
            listOf(
                "CREATE TABLE meta (name TEXT PRIMARY KEY, value TEXT NOT NULL) WITHOUT ROWID",
                "CREATE TABLE volumes (name TEXT PRIMARY KEY, version TEXT NOT NULL, generation INTEGER, " +
                    "scope TEXT NOT NULL, mounted INTEGER NOT NULL) WITHOUT ROWID",
                "CREATE TABLE files (rowid INTEGER PRIMARY KEY, volume TEXT NOT NULL, media_id INTEGER NOT NULL, " +
                    "local_id TEXT NOT NULL UNIQUE, kind TEXT NOT NULL, folder TEXT NOT NULL, name TEXT NOT NULL, " +
                    "size INTEGER NOT NULL, modified INTEGER NOT NULL, created INTEGER NOT NULL, " +
                    "arrived INTEGER NOT NULL, generation INTEGER NOT NULL, present INTEGER NOT NULL, " +
                    "sha256 TEXT, bytes INTEGER, hashed_at INTEGER, uploaded TEXT, asset_id TEXT, " +
                    "stripped INTEGER NOT NULL DEFAULT 0, upload_id TEXT, failure TEXT, " +
                    "attempts INTEGER NOT NULL DEFAULT 0, not_before INTEGER NOT NULL DEFAULT 0, " +
                    "UNIQUE (volume, media_id))",
                "CREATE INDEX files_by_arrival ON files (arrived DESC, created DESC)",
            )
    }

    @Test
    fun `whoever leaves just as the copy is done leaves none behind`() {
        var made = 0
        waiting {
            coroutineScope {
                lateinit var asking: Job
                val source =
                    object : ByteArrayInputStream(jpeg("a")) {
                        override fun close() {
                            made = copies().size
                            asking.cancel()
                        }
                    }
                asking = launch(start = CoroutineStart.LAZY) { backup.take("a.jpg") { source } }
                asking.join()
            }
            until { copies().isEmpty() }
        }
        assertEquals(1, made)
    }
}
