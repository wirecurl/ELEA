package elea.android.ui.guests

import elea.android.ui.photos.Selection
import elea.android.ui.photos.viewer.ViewerState
import elea.store.GuestBatch
import elea.store.GuestFile
import elea.store.GuestFileState
import elea.store.GuestSummary
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class GuestShelfTest {
    private fun batch(name: String) = GuestBatch(name, "Mia", sentAt = 0, "Lake", link = null)

    private fun file(
        number: Int,
        batch: GuestBatch,
        state: GuestFileState = GuestFileState.READY,
    ) = GuestFile(
        id(number),
        batch,
        state,
        isVideo = false,
        ratio = 1.5f,
        durationMs = null,
        thumbhash = null,
        deletedAt = 0,
        isRefused = false,
        duplicate = null,
    )

    private fun id(number: Int) = "0190a000-0000-7000-8000-%012x".format(number)

    private val late = batch("late")
    private val early = batch("early")
    private val files = listOf(file(1, late), file(2, late), file(3, early))

    @Test
    fun `each batch begins with a heading, which the grid counts as well`() {
        val shelf = GuestShelf(files)
        assertEquals(listOf(late, early), shelf.groups.map { it.batch })
        assertEquals(listOf(0, 2), shelf.groups.map { it.first })
        assertEquals(listOf(1, 2, 4), shelf.files.indices.map(shelf::itemOf))
        assertEquals(listOf(0, 1, 2), shelf.files.map { shelf.indexOf(it.key) })
        assertNull("that is a heading", shelf.indexOf("late"))
    }

    @Test
    fun `a batch has one heading, wherever its files are`() {
        val shelf = GuestShelf(listOf(files[0], files[2], files[1]))
        assertEquals(listOf(late, early), shelf.groups.map { it.batch })
        assertEquals(listOf(id(1), id(2), id(3)), shelf.files.map(GuestFile::id))
        assertEquals("the timeline has them in the same order", shelf.files[1].key, shelf.timeline.key(1))
    }

    @Test
    fun `a whole batch is picked at once, also one larger than the server takes at a time`() {
        val shelf = GuestShelf((1..1200).map { file(it, late) } + file(1201, early))
        val group = shelf.groups.first()
        val selection = Selection()
        selection.toggle(shelf.timeline, group.first until group.first + group.files.size)
        assertEquals(1200, shelf.picked(selection).size)
        assertEquals((1..1200).map(::id), shelf.picked(selection).map(GuestFile::id))
    }

    @Test
    fun `what was decided about is no longer picked, the rest still is`() {
        val selection = Selection(files.map(GuestFile::key).toSet())
        val left = GuestShelf(files.drop(1))
        selection.retain(left.timeline)
        assertEquals(files.drop(1).map(GuestFile::id), left.picked(selection).map(GuestFile::id))
    }

    @Test
    fun `after a decision the next one is shown, after the last one the one before`() {
        val shelf = GuestShelf(files)
        val viewer = ViewerState()
        viewer.show(shelf.timeline, 1)
        assertEquals(1, viewer.indexIn(GuestShelf(listOf(files[0], files[2])).timeline))
        viewer.show(shelf.timeline, 2)
        assertEquals(1, viewer.indexIn(GuestShelf(files.take(2)).timeline))
        assertNull("nothing is left", viewer.indexIn(GuestShelf(emptyList()).timeline))
    }

    @Test
    fun `only what the server looked into and can read is accepted`() {
        val waiting = file(4, late, GuestFileState.CHECKING)
        val broken = file(5, late, GuestFileState.UNREADABLE)
        val acceptance = Acceptance(files + waiting + broken)
        assertEquals(files, acceptance.ready)
        assertEquals(1 to 1, acceptance.checking to acceptance.unreadable)
    }

    @Test
    fun `there is a way to what guests sent while they may send, or something is left`() {
        assertTrue(GuestSummary(enabled = true, waiting = 0, refused = 0).concerns)
        assertTrue(GuestSummary(enabled = false, waiting = 0, refused = 1).concerns)
        assertFalse(GuestSummary(enabled = false, waiting = 0, refused = 0).concerns)
    }
}
