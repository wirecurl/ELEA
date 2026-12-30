package elea.android.ui.photos.viewer

import elea.core.ApiException
import elea.store.Asset
import elea.store.Resource
import elea.store.Role
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.IOException

class InFullTest {
    private val photo = resource("photo", Role.PHOTO)
    private val edit = resource("edit", null)

    private fun resource(
        id: String,
        role: Role?,
    ) = Resource(id, role, "$id.jpg", "image/jpeg", 1, isRaw = false, width = 4, height = 3)

    private fun asset(shown: Resource) =
        Asset(
            key = 1,
            isVideo = false,
            takenAt = 0,
            offsetSeconds = null,
            source = null,
            width = 4,
            height = 3,
            caption = null,
            place = null,
            isShared = false,
            libraryName = null,
            contributor = null,
            isOwn = true,
            shown,
            listOf(photo),
            showsRaw = false,
            file = photo,
        )

    private fun Asset.full(
        of: Resource,
        read: String?,
    ) = runBlocking { inFull(of, read = { read }, make = { "without an edit" }) }

    @Test
    fun `a photo the phone cannot read comes from the server`() {
        assertEquals("the file", asset(photo).full(photo, read = "the file"))
        assertEquals("without an edit", asset(photo).full(photo, read = null))
        assertEquals("the original of an edit", "without an edit", asset(edit).full(photo, read = null))
    }

    @Test
    fun `an edit that cannot be had does not show as the photo without it`() {
        assertEquals("the edit", asset(edit).full(edit, read = "the edit"))
        assertNull(asset(edit).full(edit, read = null))
    }

    @Test
    fun `tells a server out of reach from one that does not get to the originals`() {
        fun refused(code: String) = ApiException.Refused(507, code, emptyList(), null, "")
        assertEquals(FullSize.Note.OFFLINE, FullSize.Note.of(ApiException.Unreachable(IOException())))
        assertEquals(FullSize.Note.ORIGINALS_AWAY, FullSize.Note.of(refused("originals_unavailable")))
        assertEquals(FullSize.Note.FAILED, FullSize.Note.of(refused("insufficient_storage")))
        assertEquals(FullSize.Note.FAILED, FullSize.Note.of(ApiException.Unexpected(502)))
    }
}
