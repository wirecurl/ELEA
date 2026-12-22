package elea.android.ui.photos

import elea.store.Timeline
import elea.store.TimelineView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SelectionTest {
    private val timeline = timelineOf(*daily(10L..19L))
    private val selection = Selection()

    private fun shown() = (0 until timeline.size).filter { selection.contains(timeline, it) }

    @Test
    fun `picks and drops single photos`() {
        selection.toggle(12)
        selection.toggle(13)
        selection.toggle(12)
        assertEquals(setOf(13L), selection.keys)
        assertEquals(listOf(3), shown())
        selection.toggle(13)
        assertTrue(selection.isEmpty)
    }

    @Test
    fun `a finger that goes back drops what it went over`() {
        selection.toggle(15)
        selection.beginSweep(timeline, 2)
        assertTrue(selection.sweepTo(timeline, 6))
        assertFalse("nothing new", selection.sweepTo(timeline, 6))
        assertEquals(listOf(2, 3, 4, 5, 6), shown())
        selection.sweepTo(timeline, 1)
        assertEquals("what was picked before stays", listOf(1, 2, 5), shown())
        assertEquals(setOf(11L, 12L, 15L), selection.keys)
        selection.endSweep()
        assertEquals(setOf(11L, 12L, 15L), selection.keys)
    }

    @Test
    fun `a finger that begins on a picked photo drops`() {
        (12L..16L).forEach(selection::toggle)
        selection.beginSweep(timeline, 4)
        selection.sweepTo(timeline, 5)
        selection.endSweep()
        assertEquals(setOf(12L, 13L, 16L), selection.keys)
    }

    @Test
    fun `a sweep goes on when photos arrive meanwhile`() {
        selection.beginSweep(timeline, 0)
        selection.sweepTo(timeline, 1)
        val more = timelineOf(*daily(8L..19L))
        assertTrue(selection.sweepTo(more, 4))
        selection.sweepTo(more, 5)
        selection.endSweep()
        assertEquals(setOf(10L, 11L, 12L, 13L), selection.keys)
    }

    @Test
    fun `picks a month, and drops it once all of it is picked`() {
        selection.toggle(11)
        selection.toggle(timeline, 0..2)
        assertEquals(setOf(10L, 11L, 12L), selection.keys)
        selection.toggle(timeline, 0..2)
        assertTrue(selection.isEmpty)
    }

    @Test
    fun `forgets photos that are gone`() {
        listOf(11L, 12L).forEach(selection::toggle)
        selection.retain(timelineOf(*daily(12L..19L)))
        assertEquals(setOf(12L), selection.keys)
    }

    @Test
    fun `sums up what is picked`() {
        val timeline =
            timelineOf(
                *daily(1L..4L),
                flags =
                    mapOf(
                        1L to Timeline.FAVOURITE,
                        2L to Timeline.FAVOURITE + Timeline.SHARED,
                        3L to Timeline.VIDEO,
                        4L to Timeline.ARCHIVED,
                    ),
            )
        assertEquals(picked(2, favourites = true, shared = true), pickedOf(timeline) { it < 2 })
        assertEquals(picked(2, shared = true), pickedOf(timeline) { it in 1..2 })
        assertEquals(picked(1, archived = true), pickedOf(timeline) { it == 3 })
        assertEquals(picked(2), pickedOf(timeline) { it >= 2 })
        assertNull(pickedOf(timeline) { false })
    }

    private fun picked(
        count: Int,
        favourites: Boolean = false,
        archived: Boolean = false,
        shared: Boolean = false,
    ) = Picked(count, favourites, archived, shared)

    @Test
    fun `offers what each view allows`() {
        assertEquals(
            listOf(Action.FAVOURITE, Action.ADD_TO_ALBUM, Action.ARCHIVE, Action.TRASH),
            actionsFor(TimelineView.LIBRARY, picked(1)),
        )
        assertEquals(
            listOf(Action.UNFAVOURITE, Action.ADD_TO_ALBUM, Action.UNARCHIVE, Action.TRASH),
            actionsFor(TimelineView.ARCHIVE, picked(1, favourites = true, archived = true)),
        )
        assertEquals(listOf(Action.RESTORE), actionsFor(TimelineView.TRASH, picked(1, favourites = true)))
    }

    @Test
    fun `an album also lets its photos go, and has archived ones`() {
        val album = TimelineView.Album("a")
        assertEquals(
            listOf(Action.FAVOURITE, Action.ADD_TO_ALBUM, Action.REMOVE_FROM_ALBUM, Action.ARCHIVE, Action.TRASH),
            actionsFor(album, picked(2)),
        )
        assertEquals(Action.UNARCHIVE, actionsFor(album, picked(1, archived = true))[3])
    }
}
