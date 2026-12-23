package elea.backup

import elea.core.SessionState
import elea.media.Access
import elea.media.CAMERA_FOLDER
import elea.media.Clock
import elea.media.FakePhone
import elea.media.Folder
import elea.media.MediaAccess
import elea.media.MediaKey
import elea.media.MediaKind
import elea.media.PRIMARY
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds

class BackupTest {
    private class FakeJobs : Jobs {
        val asked = MutableStateFlow<Map<Occasion, Wake>>(emptyMap())
        val scheduled = CopyOnWriteArrayList<Occasion>()
        val transfers = CopyOnWriteArrayList<Conditions>()
        var onSchedule: (Wake) -> Unit = {}

        override fun knows(wake: Wake) = asked.value[wake.occasion]?.conditions == wake.conditions

        override fun schedule(wake: Wake) {
            // Read first: a test that waits for [asked] sets it for what is asked for after that.
            val told = onSchedule
            scheduled += wake.occasion
            asked.update { it + (wake.occasion to wake) }
            told(wake)
        }

        override fun cancel(occasion: Occasion) = asked.update { it - occasion }

        override fun cancelTransfer() = transfers.clear()

        override fun transfer(conditions: Conditions) {
            transfers += conditions
        }
    }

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
        backup = Backup(record, phone, device, session.state, jobs, { told += it }, scope, now = clock)
    }

    @After
    fun stop() {
        scope.cancel()
        server.stop()
    }

    private fun <T> waiting(block: suspend () -> T): T = runBlocking { withTimeout(10.seconds) { block() } }

    private fun handedOver(device: String?) = waiting { while (record.device != device) delay(5) }

    private fun turnOn() {
        handedOver("device")
        backup.change { it.copy(on = true) }
        waiting { while (!record.settings.on) delay(5) }
        waiting { jobs.asked.first { Occasion.ROUTINE in it && Occasion.MEDIA in it } }
    }

    private fun job(occasion: Occasion?) =
        waiting {
            val end = backup.run(occasion)
            backup.finished(occasion, end)
            end
        }

    private fun status(condition: (BackupStatus) -> Boolean) = waiting { backup.status.first(condition) }

    @Test
    fun `is off until the user turns it on, and then asks for its jobs`() {
        phone.add("a.jpg")
        backup.opened()
        assertFalse(backup.settings.value.on)
        assertEquals(0, status { true }.photosLeft)

        turnOn()

        assertEquals(1, status { it.photosLeft == 1 }.photosLeft)
        assertEquals(Occasion.entries.toSet(), waiting { jobs.asked.first { it.size == 3 } }.keys)
        assertEquals(Duration.ZERO, jobs.asked.value[Occasion.LEFT]?.delay)
        assertTrue("one photo is no long transfer", jobs.transfers.isEmpty())
        assertTrue(record.settings.on)

        backup.change { it.copy(on = false) }
        waiting { jobs.asked.first { it.isEmpty() } }
    }

    @Test
    fun `a job uploads and asks for the next new media`() {
        turnOn()
        phone.add("a.jpg")

        assertNull(job(Occasion.MEDIA))

        assertEquals(1, server.assets.size)
        assertEquals(setOf(Occasion.MEDIA, Occasion.ROUTINE), jobs.asked.value.keys)
        assertEquals("its turn uses the job for new media up", 2, jobs.scheduled.count { it == Occasion.MEDIA })
        val status = status { !it.running && it.photosBackedUp == 1 }
        assertNull(status.waiting)
        assertEquals(clock.millis, status.lastSuccessMillis)
    }

    @Test
    fun `jobs that overlap upload a file once`() {
        turnOn()
        repeat(20) { phone.add("$it.jpg") }

        waiting { Occasion.entries.map { scope.async { backup.run(it) } }.awaitAll() }

        assertEquals(20, server.sent().size)
    }

    @Test
    fun `a job that runs is asked for with new conditions only after its turn`() {
        turnOn()
        phone.add("a.jpg")
        val overMobile = Conditions(overMobile = true, charging = false)
        var during: Conditions? = null
        server.instead = {
            server.instead = { null }
            backup.change { it.copy(photosOverMobile = true) }
            waiting { jobs.asked.first { it[Occasion.LEFT]?.conditions == overMobile } }
            during = jobs.asked.value[Occasion.MEDIA]?.conditions
            null
        }

        assertNull(job(Occasion.MEDIA))

        assertEquals(Conditions(overMobile = false, charging = false), during)
        assertEquals(overMobile, jobs.asked.value[Occasion.MEDIA]?.conditions)
    }

    @Test
    fun `should Android kill the app during a run, the rest is taken up again`() {
        turnOn()
        phone.add("a.jpg")
        var during: Wake? = null
        server.instead = {
            during = during ?: jobs.asked.value[Occasion.LEFT]
            null
        }

        assertNull(job(Occasion.MEDIA))

        assertEquals(1.minutes, during?.delay)
        assertNull(jobs.asked.value[Occasion.LEFT])
    }

    @Test
    fun `a new process asks for new media anew, since the job of a killed one is stuck`() {
        turnOn()
        assertEquals(1, jobs.scheduled.count { it == Occasion.MEDIA })

        backup = Backup(record, phone, device, session.state, jobs, { told += it }, scope, now = clock)
        assertNull(job(Occasion.LEFT))

        assertEquals(2, jobs.scheduled.count { it == Occasion.MEDIA })
    }

    @Test
    fun `a photo taken while its job is asked for anew is not forgotten`() {
        turnOn()
        jobs.onSchedule = {
            if (it.occasion == Occasion.MEDIA) {
                jobs.onSchedule = {}
                phone.add("late.jpg")
            }
        }

        assertNull(job(Occasion.MEDIA))

        assertNotNull(jobs.asked.value[Occasion.LEFT])
        assertNull(job(Occasion.LEFT))
        assertEquals(1, server.assets.size)
    }

    @Test
    fun `coming to the screen and the routine leave what waits alone`() {
        turnOn()
        backup.opened()
        assertNull(job(Occasion.ROUTINE))
        assertNull(job(Occasion.ROUTINE))

        assertEquals(1, jobs.scheduled.count { it == Occasion.ROUTINE })
        assertEquals(1, jobs.scheduled.count { it == Occasion.MEDIA })
    }

    @Test
    fun `much to do on the screen becomes a transfer the user sees`() {
        repeat(21) { phone.add("$it.jpg") }
        turnOn()

        waiting { while (jobs.transfers.isEmpty()) delay(5) }
        assertEquals(Conditions(overMobile = false, charging = false), jobs.transfers.first())
    }

    @Test
    fun `says once that the server signed the phone out, and takes it back after signing in`() {
        turnOn()
        phone.add("a.jpg")
        server.instead = { FakeServer.error(401, "unauthenticated") }

        assertEquals(Waiting.SIGNED_OUT, job(Occasion.MEDIA))
        assertEquals(Waiting.SIGNED_OUT, job(Occasion.ROUTINE))

        assertEquals(listOf<Waiting?>(Waiting.SIGNED_OUT), told)
        assertEquals(setOf(Occasion.ROUTINE), jobs.asked.value.keys)
        assertEquals(Waiting.SIGNED_OUT, status { it.waiting != null }.waiting)

        server.instead = { null }
        session.signIn("again")
        waiting { jobs.asked.first { Occasion.LEFT in it } }
        assertNull(job(Occasion.LEFT))
        assertEquals(listOf(Waiting.SIGNED_OUT, null), told)
    }

    @Test
    fun `signing out deletes what it knows and stops`() {
        phone.add("a.jpg")
        turnOn()
        assertNull(job(Occasion.LEFT))
        phone.add("b.jpg")

        session.state.value = SessionState.SignedOut

        waiting { jobs.asked.first { it.isEmpty() } }
        waiting { backup.settings.first { !it.on } }
        assertEquals(emptyList<BackedFile>(), record.files(PRIMARY))
        assertNull(record.user)
        assertEquals(BackupSettings(), record.settings)
    }

    @Test
    fun `signing out during an upload ends it before the record goes`() {
        phone.add("a.jpg")
        turnOn()
        server.instead = {
            session.state.value = SessionState.SignedOut
            Thread.sleep(200)
            null
        }
        val run = scope.async { backup.run(Occasion.LEFT) }

        waiting { backup.settings.first { !it.on } }
        assertEquals("the job ends as any other", Waiting.TURN, waiting { run.await() })

        assertEquals(emptyList<BackedFile>(), record.files(PRIMARY))
    }

    @Test
    fun `someone else begins with nothing of the user before`() {
        phone.add("a.jpg")
        turnOn()
        assertNull(job(Occasion.LEFT))

        session.signIn("other device", user = "other")

        waiting { backup.settings.first { !it.on } }
        handedOver("other device")
        assertEquals(emptyList<BackedFile>(), record.files(PRIMARY))
        assertNull(job(Occasion.ROUTINE))
        assertEquals(1, server.sent().size)
    }

    @Test
    fun `an expired sign-in keeps everything until the same user is back`() {
        phone.add("a.jpg")
        turnOn()
        assertNull(job(Occasion.LEFT))
        session.state.update {
            val before = it as SessionState.SignedIn // Signed in at the start.
            SessionState.Expired(before.api.server, before.me)
        }
        waiting { jobs.asked.first { it.keys == setOf(Occasion.ROUTINE) } }
        assertEquals("told without a job", listOf<Waiting?>(Waiting.SIGNED_OUT), told)
        phone.opened.clear()

        session.signIn("again")

        waiting { jobs.asked.first { Occasion.LEFT in it } }
        assertNull(job(Occasion.LEFT))
        assertTrue(backup.settings.value.on)
        assertEquals("the server had it by its hash", 1, server.sent().size)
        assertTrue("and it was not read again", phone.opened.isEmpty())
        assertEquals(listOf(Waiting.SIGNED_OUT, null), told)
    }

    @Test
    fun `says nothing about an expired sign-in while it is off`() {
        handedOver("device")
        session.state.update {
            val before = it as SessionState.SignedIn // Signed in at the start.
            SessionState.Expired(before.api.server, before.me)
        }
        session.signIn("again")

        handedOver("again")
        assertTrue(told.none { it != null })
    }

    @Test
    fun `a job that starts the process waits until the sign-in is read`() {
        turnOn()
        phone.add("a.jpg")
        val signedIn = session.state.value
        session.state.value = SessionState.Starting
        val run = scope.async { backup.run(Occasion.MEDIA) }
        Thread.sleep(50)
        assertTrue(run.isActive)

        session.state.value = signedIn

        assertNull(waiting { run.await() })
        assertEquals(1, server.assets.size)
    }

    @Test
    fun `signing out in the app is no news`() {
        turnOn()
        session.state.value = SessionState.SignedOut
        handedOver(null)

        job(Occasion.MEDIA)

        assertTrue(told.none { it != null })
    }

    @Test
    fun `tells what it waits for`() {
        phone.add("a.jpg")
        turnOn()
        device.value = device.value.copy(network = Network.MOBILE)
        assertEquals(Waiting.WIFI, status { it.waiting == Waiting.WIFI }.waiting)
        device.value = device.value.copy(network = Network.UNMETERED)
        assertEquals(Waiting.TURN, status { it.waiting == Waiting.TURN }.waiting)

        phone.access = phone.access.copy(locations = false)
        backup.opened()
        assertEquals(Waiting.LOCATION_ACCESS, status { it.waiting == Waiting.LOCATION_ACCESS }.waiting)
        phone.access = MediaAccess(Access.NONE, Access.NONE, locations = false)
        backup.opened()
        assertEquals(Waiting.MEDIA_ACCESS, status { it.waiting == Waiting.MEDIA_ACCESS }.waiting)
    }

    @Test
    fun `sends files again with their position as soon as it may read it`() {
        phone.add("a.jpg", "GPS and pixels".encodeToByteArray())
        phone.access = phone.access.copy(locations = false)
        backup.change { it.copy(on = true, withoutLocations = true) }
        waiting { jobs.asked.first { Occasion.LEFT in it } }
        assertNull(job(Occasion.LEFT))
        assertFalse(Occasion.LEFT in jobs.asked.value)

        phone.access = phone.access.copy(locations = true)
        backup.opened()

        waiting { jobs.asked.first { Occasion.LEFT in it } }
        assertNull(job(Occasion.LEFT))
        assertEquals(2, server.sent().size)
    }

    @Test
    fun `an interrupted job asks for its turn again and for what is left`() {
        phone.add("a.jpg")
        turnOn()
        waiting { jobs.asked.first { Occasion.LEFT in it } }

        backup.interruptedBy(Occasion.MEDIA)

        waiting { while (jobs.scheduled.count { it == Occasion.MEDIA } < 2) delay(5) }
        assertNotNull(jobs.asked.value[Occasion.LEFT])
    }

    @Test
    fun `a file the server refused is sent again on demand`() {
        val key = phone.add("a.jpg")
        turnOn()
        server.instead =
            { if (it.url.encodedPath.endsWith("uploads")) FakeServer.error(413, "payload_too_large") else null }
        assertNull(job(Occasion.LEFT))
        assertEquals(1, status { it.failed == 1 }.failed)
        assertEquals("payload_too_large", waiting { backup.failed.first { it.isNotEmpty() } }.single().reason)

        server.instead = { null }
        backup.retry(key)
        waiting { jobs.asked.first { Occasion.LEFT in it } }
        assertNull(job(Occasion.LEFT))
        assertEquals(FileState.BACKED_UP, waiting { backup.file(key).first() }?.state)
        assertNull(waiting { backup.file(MediaKey(PRIMARY, 99)).first() })
    }

    @Test
    fun `lists the camera's folder first`() {
        repeat(3) { phone.add("w$it.jpg", folder = "Pictures/WhatsApp/") }
        phone.add("s.png", folder = "DCIM/Screenshots/")
        phone.add("a.mp4", kind = MediaKind.VIDEO)

        val folders = waiting { backup.folders() }

        assertEquals(listOf(CAMERA_FOLDER, "Pictures/WhatsApp/", "DCIM/Screenshots/"), folders.map { it.path })
        assertEquals(Folder(CAMERA_FOLDER, photos = 0, videos = 1), folders.first())
    }
}
