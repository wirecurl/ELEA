package elea.android.ui.photos.versions

import androidx.compose.ui.graphics.ImageBitmap
import elea.android.ui.photos.versions.ShownState.Place
import elea.android.ui.photos.viewer.Image
import elea.android.ui.photos.viewer.OtherEdit
import elea.core.Area
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.store.PhotoState
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class VersionLookTest {
    private val upright = PhotoEdit(quarterTurns = 1, crop = Area(0.0, 0.0, 1.0, 0.5))
    private val turned = ShownState(Place.Named("a"), PhotoState(upright, "{}"), isShown = false)
    private val flipped = ShownState(Place.Named("b"), PhotoState(PhotoEdit(mirrored = true), "{}"), isShown = false)
    private val original = ShownState(Place.Original, PhotoState.ORIGINAL, isShown = true)
    private val states = listOf(turned, flipped, original)
    private val look = VersionLook()
    private val image = Image(300, 200)

    @Test
    fun `what the photo shows is looked at until another is picked, and again once that is gone`() {
        assertEquals(original, look.pickedOf(states))
        look.pick(turned)
        assertEquals(turned, look.pickedOf(states))
        assertEquals("dropped elsewhere", original, look.pickedOf(states - turned))
    }

    @Test
    fun `what the photo shows is looked at again once that is something else`() {
        fun showing(shown: ShownState) = states.map { it.copy(isShown = it.place == shown.place) }
        look.keepUp(showing(original))
        look.pick(turned)
        val others = showing(original).filter { it.place != flipped.place }
        look.keepUp(others)
        assertEquals("only another version went", turned.place, look.pickedOf(others).place)

        look.keepUp(showing(turned))
        assertEquals("chosen", turned.place, look.pickedOf(showing(turned)).place)
        look.keepUp(showing(original))
        assertEquals("undone", original.place, look.pickedOf(showing(original)).place)

        look.pick(turned)
        look.keepUp(showing(flipped))
        assertEquals("edited", flipped.place, look.pickedOf(showing(flipped)).place)
        look.keepUp(showing(original))
        assertEquals("and that undone", original.place, look.pickedOf(showing(original)).place)
    }

    @Test
    fun `a version is followed to its new name`() {
        look.pick(turned)
        look.follow("b", "c")
        assertEquals(turned, look.pickedOf(states))
        look.follow("a", "c")
        val renamed = turned.copy(place = Place.Named("c"))
        assertEquals(renamed, look.pickedOf(listOf(renamed, flipped, original)))
    }

    @Test
    fun `what shows stays until the next one is drawn`() =
        runTest {
            look.show(turned) { image }
            assertSame(image, look.picture)
            assertNull(look.note)

            val next = CompletableDeferred<ImageBitmap?>()
            backgroundScope.launch { look.show(flipped) { next.await() } }
            runCurrent()
            assertSame(image, look.picture)
            assertEquals(VersionNote.LOADING, look.note)
            val other = Image(200)
            next.complete(other)
            runCurrent()
            assertSame(other, look.picture)
            assertNull(look.note)
        }

    @Test
    fun `the picture stays where the photo comes to show as it, and goes with the next`() =
        runTest {
            look.show(turned) { image }
            look.show(turned.copy(isShown = true)) { error("it is there") }
            assertSame(image, look.picture)
            look.show(original) { error("the photo shows it") }
            assertNull(look.picture)
            assertFalse(look.takesRoom)
        }

    @Test
    fun `one that cannot be drawn leaves the photo as it is and says so`() =
        runTest {
            look.show(turned) { image }
            look.show(flipped) { null }
            assertNull(look.picture)
            assertEquals(VersionNote.FAILED, look.note)

            look.show(turned.copy(isKnown = false)) { error("nobody can") }
            assertEquals(VersionNote.UNKNOWN, look.note)
            look.show(original.copy(isKnown = false)) { error("it shows already") }
            assertNull(look.note)
        }

    @Test
    fun `nothing is held once it ends, and it begins anew`() =
        runTest {
            look.pick(turned)
            look.show(turned) { image }
            assertTrue(look.takesRoom)
            look.end()
            assertNull(look.picture)
            assertFalse(look.takesRoom)
            assertEquals(original, look.pickedOf(states))
        }

    @Test
    fun `the size of the file is told from the picture where nobody knows it`() =
        runTest {
            assertNull(look.comparison(null, PhotoEdit.NONE))
            look.show(turned) { image }
            // 300 by 200 is the half of 300 by 400, which stood on its side.
            assertEquals(
                OtherEdit(PhotoSize(400, 300), PhotoEdit.NONE, upright),
                look.comparison(null, PhotoEdit.NONE),
            )
            assertEquals(PhotoSize(4000, 3000), look.comparison(PhotoSize(4000, 3000), PhotoEdit.NONE)?.size)
        }
}
