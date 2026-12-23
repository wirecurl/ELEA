package elea.backup

import elea.media.MediaKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import kotlin.time.Duration
import kotlin.time.Duration.Companion.hours
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes

class PlanTest {
    private val on = BackupSettings(on = true)
    private val wifi = Conditions(overMobile = false, charging = false)
    private val nothing = Count(0, 0)

    private fun left(
        settings: BackupSettings,
        waiting: Waiting?,
        left: Count,
        rest: Duration = Duration.ZERO,
    ) = plan(settings, waiting, left, rest).find { it.occasion == Occasion.LEFT }

    @Test
    fun `asks for nothing while the backup is off but for what was shared`() {
        val off = BackupSettings()
        assertEquals(emptyList<Wake>(), plan(off, null, nothing, Duration.ZERO))
        assertEquals(listOf(Occasion.LEFT), plan(off, null, Count(3, 3), Duration.ZERO).map { it.occasion })
        assertEquals(emptyList<Wake>(), plan(off, Waiting.SIGNED_OUT, Count(3, 3), Duration.ZERO))
    }

    @Test
    fun `only what was shared goes without the backup or access to the phone's photos`() {
        assertEquals(Lane.SHARED, BackupSettings().lane(null))
        assertEquals(Lane.ALL, on.lane(null))
        assertEquals(Lane.ALL, on.lane(Waiting.WIFI))
        assertEquals(Lane.SHARED, on.lane(Waiting.MEDIA_ACCESS))
        assertEquals(Lane.SHARED, on.lane(Waiting.LOCATION_ACCESS))
    }

    @Test
    fun `waits for new media, and looks now and then while charging`() {
        assertEquals(
            setOf(Wake(Occasion.MEDIA, wifi), Wake(Occasion.ROUTINE, wifi.copy(charging = true))),
            plan(on, null, nothing, Duration.ZERO).toSet(),
        )
    }

    @Test
    fun `new media does not wake what only the user can put right`() {
        for (waiting in listOf(Waiting.SIGNED_OUT, Waiting.LOCAL_NETWORK)) {
            assertEquals(listOf(Occasion.ROUTINE), plan(on, waiting, Count(1, 0), Duration.ZERO).map { it.occasion })
        }
        for (waiting in listOf(Waiting.MEDIA_ACCESS, Waiting.LOCATION_ACCESS)) {
            assertEquals(listOf(Occasion.ROUTINE), plan(on, waiting, nothing, Duration.ZERO).map { it.occasion })
            assertEquals("what was shared goes", wifi, left(on, waiting, Count(1, 0))?.conditions)
        }
    }

    @Test
    fun `waits for Wi-Fi when only that lets the rest go`() {
        val photosOverMobile = on.copy(photosOverMobile = true)

        assertEquals(wifi, left(photosOverMobile, Waiting.WIFI, Count(0, 2))?.conditions)
        assertEquals(wifi.copy(overMobile = true), left(photosOverMobile, Waiting.NETWORK, Count(1, 2))?.conditions)
        assertEquals(
            "a photo may come while videos wait",
            wifi.copy(overMobile = true),
            plan(photosOverMobile, Waiting.WIFI, Count(0, 2), Duration.ZERO)
                .single { it.occasion == Occasion.MEDIA }
                .conditions,
        )
        assertEquals(wifi.copy(charging = true), left(on.copy(onlyWhileCharging = true), null, Count(1, 0))?.conditions)
    }

    @Test
    fun `lets the server and the battery saver rest`() {
        assertEquals(5.minutes, left(on, Waiting.SERVER, Count(1, 0), rest = 5.minutes)?.delay)
        assertEquals(1.hours, left(on, Waiting.BATTERY_SAVER, Count(1, 0))?.delay)
    }

    @Test
    fun `the rest is the longest anyone asked for`() {
        val last = LastRun(0, null, 1, retryMillis = 1000, quietMillis = 3000)

        assertEquals(2500.milliseconds, last.rest(nextDueMillis = 2000, nowMillis = 500))
        assertEquals(4500.milliseconds, last.rest(nextDueMillis = 5000, nowMillis = 500))
        assertEquals(Duration.ZERO, last.rest(nextDueMillis = null, nowMillis = 9000))
    }

    @Test
    fun `holds back by network, charge and battery saver`() {
        val good = DeviceState(Network.UNMETERED, charging = false, batterySaver = false)
        val anywhere = on.copy(photosOverMobile = true, videosOverMobile = true)

        assertNull(on.hold(good, MediaKind.PHOTO))
        assertEquals(Waiting.NETWORK, anywhere.hold(good.copy(network = Network.NONE), MediaKind.PHOTO))
        assertEquals(Waiting.ROAMING, anywhere.hold(good.copy(network = Network.ROAMING), MediaKind.PHOTO))
        assertEquals(Waiting.WIFI, on.hold(good.copy(network = Network.MOBILE), MediaKind.PHOTO))
        val photos = on.copy(photosOverMobile = true)
        assertNull(photos.hold(good.copy(network = Network.MOBILE), MediaKind.PHOTO))
        assertEquals(Waiting.WIFI, photos.hold(good.copy(network = Network.MOBILE), MediaKind.VIDEO))
        assertEquals(Waiting.CHARGING, on.copy(onlyWhileCharging = true).hold(good, MediaKind.PHOTO))
        assertEquals(Waiting.BATTERY_SAVER, on.hold(good.copy(batterySaver = true), MediaKind.PHOTO))
    }

    @Test
    fun `tells why files are left`() {
        val good = DeviceState(Network.UNMETERED, charging = false, batterySaver = false)

        assertNull(idle(on, good, nothing, Duration.ZERO))
        assertEquals(Waiting.TURN, idle(on, good, Count(1, 0), Duration.ZERO))
        assertEquals(Waiting.SERVER, idle(on, good, Count(1, 0), 5.minutes))
        assertEquals(Waiting.WIFI, idle(on, good.copy(network = Network.MOBILE), Count(1, 1), Duration.ZERO))
        val photos = on.copy(photosOverMobile = true)
        assertEquals(Waiting.TURN, idle(photos, good.copy(network = Network.MOBILE), Count(1, 1), Duration.ZERO))
    }
}
