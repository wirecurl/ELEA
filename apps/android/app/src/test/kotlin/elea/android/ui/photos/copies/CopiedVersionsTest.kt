package elea.android.ui.photos.copies

import elea.android.ui.photos.versions.ShownState
import elea.android.ui.photos.versions.ShownState.Place
import elea.core.PhotoEdit
import elea.store.PhotoState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CopiedVersionsTest {
    private fun turned(quarters: Int) = PhotoState(PhotoEdit.NONE.copy(quarterTurns = quarters), "{}")

    private val print = ShownState(Place.Named("Print"), turned(1), isShown = false)
    private val wall = ShownState(Place.Named("Wall"), turned(2), isShown = true)
    private val original = ShownState(Place.Original, PhotoState.ORIGINAL, isShown = false)
    private val states = listOf(print, wall, original)

    private fun CopiedVersions.tap(state: ShownState) = CopiedVersions.of(states, after(state))

    @Test
    fun `begins with what the photo shows, which is the order every server knows`() {
        val versions = CopiedVersions.of(states, keys = null)
        assertEquals(listOf(wall), versions.ticked)
        assertEquals(emptyList<PhotoState>(), versions.toOrder)
    }

    @Test
    fun `orders what is ticked in the order of the tiles, not of the taps`() {
        val all = CopiedVersions.of(states, keys = null).tap(original).tap(print)
        assertEquals(listOf(print.state, wall.state, original.state), all.toOrder)
        val others = all.tap(wall)
        assertEquals(listOf(print.state, original.state), others.toOrder)
        assertEquals("none is ticked by itself again", emptyList<ShownState>(), others.tap(print).tap(original).ticked)
    }

    @Test
    fun `begins again with what was ordered before, as far as it is there`() {
        val before = listOf(turned(3), PhotoState.ORIGINAL)
        assertEquals(listOf("original"), CopiedVersions.keysOf(states, before))
        assertNull("that was what the photo shows", CopiedVersions.keysOf(states, emptyList()))
    }

    @Test
    fun `one that only a later app knows goes along as what the photo shows alone`() {
        val later = ShownState(Place.Named("Later"), turned(3), isShown = false, isKnown = false)
        assertFalse(CopiedVersions.canGo(later))
        assertTrue(CopiedVersions.canGo(later.copy(isShown = true)))
        assertTrue(CopiedVersions.canGo(print))
    }
}
