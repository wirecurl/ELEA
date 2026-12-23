package elea.android.ui.corrections

import elea.store.Asset
import elea.store.CaptureSource
import elea.store.Coordinates
import elea.store.Metadata
import elea.store.Place
import elea.store.QueuedLocation
import elea.store.Resource
import elea.store.Role
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class LocationKnownTest {
    private val sahara = Coordinates(19.2, 2.3)
    private val lisbon = Coordinates(38.7, -9.1)

    @Test
    fun `without the server a photo with no place may still have a position`() {
        assertFalse(isNowhere(asset(), metadata = null))
        assertFalse(isNowhere(asset(), Metadata(location = sahara)))
        assertTrue(isNowhere(asset(), Metadata()))
        assertFalse(isNowhere(asset(place = Place("Lisbon", null, "PT")), metadata = null))
    }

    @Test
    fun `a removed location is gone before the server knows`() {
        val asset = asset(queued = QueuedLocation.None)
        assertTrue(isNowhere(asset, metadata = null))
        assertTrue(isNowhere(asset, Metadata(location = sahara)))
        assertNull(positionOf(asset, Metadata(location = sahara)))
    }

    @Test
    fun `a queued position hides that of the server`() {
        val asset = asset(queued = QueuedLocation.At(lisbon))
        assertEquals(lisbon, positionOf(asset, Metadata(location = sahara)))
        assertFalse(isNowhere(asset, Metadata()))
    }

    @Test
    fun `a correction taken back says nothing of the position`() {
        val asset = asset(queued = QueuedLocation.AsBefore)
        assertNull(positionOf(asset, Metadata(location = sahara)))
        assertFalse(isNowhere(asset, Metadata()))
    }

    private fun asset(
        place: Place? = null,
        queued: QueuedLocation? = null,
    ): Asset {
        val photo = Resource("photo", Role.PHOTO, "photo.jpg", "image/jpeg", 1, isRaw = false, width = 4, height = 3)
        return Asset(
            key = 1,
            isVideo = false,
            takenAt = 0,
            offsetSeconds = null,
            source = CaptureSource.LOCAL,
            width = 4,
            height = 3,
            caption = null,
            place = place,
            isShared = false,
            libraryName = null,
            contributor = null,
            isOwn = true,
            shown = photo,
            resources = listOf(photo),
            showsRaw = false,
            queuedLocation = queued,
        )
    }
}
