package elea.android.ui.hidden

import elea.store.Expiry
import elea.store.HiddenPhoto
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test
import java.util.UUID

class HiddenDeskTest {
    private val here = photo()
    private val inTrash = photo(isInTrash = true)

    private fun photo(isInTrash: Boolean = false) =
        HiddenPhoto(
            id = UUID.randomUUID().toString(),
            isVideo = false,
            isLive = false,
            isRaw = false,
            ratio = 1.5f,
            takenAt = 0,
            durationMs = null,
            thumbhash = null,
            isShared = false,
            isForeign = false,
            expiry = if (isInTrash) Expiry(at = null, by = null) else null,
        )

    @Test
    fun `only what is in the trash can be restored or deleted for good`() {
        assertEquals(listOf(HiddenAction.UNHIDE, HiddenAction.TRASH), actionsFor(listOf(here)))
        assertEquals(
            listOf(HiddenAction.UNHIDE, HiddenAction.RESTORE, HiddenAction.DELETE),
            actionsFor(listOf(inTrash)),
        )
        assertEquals(listOf(HiddenAction.UNHIDE, HiddenAction.TRASH), actionsFor(listOf(inTrash, here)))
    }

    @Test
    fun `the trash takes only what is not there yet, showing again takes all`() {
        assertEquals(listOf(here), changedBy(HiddenAction.TRASH, listOf(inTrash, here)))
        assertEquals(listOf(inTrash, here), changedBy(HiddenAction.UNHIDE, listOf(inTrash, here)))
    }

    @Test
    fun `the shelf finds the photo a tile stands for`() {
        val shelf = HiddenShelf(listOf(here, inTrash))
        assertEquals(2, shelf.timeline.size)
        assertSame(inTrash, shelf[inTrash.key])
        assertNull(shelf[photo().key])
    }
}
