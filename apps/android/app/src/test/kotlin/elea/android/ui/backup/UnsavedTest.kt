package elea.android.ui.backup

import elea.backup.BackedFile
import elea.backup.BackupSettings
import elea.backup.BackupStatus
import elea.backup.FailedFile
import elea.backup.FileState
import elea.backup.Transfer
import elea.backup.Waiting
import elea.media.Access
import elea.media.MediaAccess
import elea.media.MediaKey
import elea.media.MediaKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class UnsavedTest {
    private val key = MediaKey("external_primary", 1)
    private val other = MediaKey("external_primary", 2)
    private val on = BackupSettings(on = true)
    private val pending = BackedFile(key, "a", FileState.PENDING, sha256 = null, assetId = null)

    private fun status(
        waiting: Waiting? = null,
        sending: MediaKey? = null,
    ) = BackupStatus(
        photosLeft = 1,
        videosLeft = 0,
        bytesLeft = 1,
        sharedLeft = 0,
        photosBackedUp = 0,
        videosBackedUp = 0,
        failed = 0,
        deleted = 0,
        running = sending != null,
        transfer = sending?.let { Transfer(it, MediaKind.PHOTO, "a.jpg", 0, 1) },
        waiting = waiting,
        retryMillis = 0,
        lastRunMillis = null,
        lastSuccessMillis = null,
        access = MediaAccess(Access.ALL, Access.ALL, locations = true),
    )

    @Test
    fun `says why a file is only on the phone`() {
        val refused = listOf(FailedFile(key, MediaKind.PHOTO, "a.jpg", "unsupported_media"))

        fun why(
            file: BackedFile? = pending,
            failed: List<FailedFile> = emptyList(),
            status: BackupStatus = status(),
            settings: BackupSettings = on,
        ) = unsaved(key, file, failed, status, settings)
        assertEquals(Unsaved.Off, why(file = null, settings = BackupSettings()))
        assertEquals(Unsaved.Off, why(failed = refused, settings = BackupSettings()))
        assertEquals(Unsaved.Held(Waiting.WIFI), why(status = status(Waiting.WIFI)))
        assertEquals("trying again is of no use", Unsaved.Refused("unsupported_media"), why(failed = refused))
        assertNull("another one was refused", unsaved(other, pending.copy(key = other), refused, status(), on))
        assertEquals(Unsaved.Sending, why(status = status(sending = key)))
        assertNull("it is another one's turn", why(status = status(sending = other)))
        val taken = pending.copy(state = FileState.BACKED_UP)
        assertEquals("deleted there", Unsaved.Gone, why(taken, settings = BackupSettings()))
    }
}
