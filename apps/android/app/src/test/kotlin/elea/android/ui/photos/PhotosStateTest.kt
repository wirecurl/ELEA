package elea.android.ui.photos

import androidx.compose.foundation.ScrollState
import elea.android.ui.photos.viewer.ViewerState
import elea.store.Stack
import elea.store.Timeline
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PhotosStateTest {
    private val selection = Selection()

    /** With 3 open of the stack 2, 3 and 4, which shows as 2. */
    private val viewer =
        ViewerState().apply {
            follow(timelineOf(*daily(listOf(1L, 2L, 5L))), 3, entry = 2)
        }
    private val state = PhotosState(GridState(), selection, viewer, ScrollState(0))

    private fun stack(
        vararg photos: Long,
        current: Long,
    ) = Stack(timelineOf(*daily(photos.asIterable())), keyPhoto = photos.first(), current)

    private suspend fun show(
        vararg keys: Long,
        stackOf: suspend (Long) -> Stack?,
    ): Timeline {
        val timeline = timelineOf(*daily(keys.asIterable()))
        state.show(timeline, stackOf) { null }
        return timeline
    }

    @Test
    fun `an open photo stays open when its stack shows as another one`() =
        runTest {
            val timeline = show(1, 4, 5) { stack(4, 2, 3, current = it) }

            assertEquals(3L, viewer.key)
            assertEquals(1, viewer.indexIn(timeline))
        }

    @Test
    fun `the next one of its stack takes the place of an open photo that is gone`() =
        runTest {
            val timeline = show(1, 2, 5) { stack(2, 4, current = 4) }

            assertEquals(4L, viewer.key)
            assertEquals(1, viewer.indexIn(timeline))
        }

    @Test
    fun `without anything left of its stack, what is now in its place is shown`() =
        runTest {
            val timeline = show(1, 5) { null }

            assertEquals(1, viewer.indexIn(timeline))
        }

    @Test
    fun `a photo turned to while the store is asked stays`() =
        runTest {
            show(1, 2, 5) {
                viewer.turnWithin(4)
                stack(2, 3, 4, current = it)
            }

            assertEquals(4L, viewer.key)
            assertEquals(2L, viewer.entry)
        }

    @Test
    fun `the viewer that already went on from a photo that is gone stays with its stack`() =
        runTest {
            val timeline =
                show(1, 4, 5) {
                    viewer.turnWithin(4)
                    stack(4, 6, current = 4)
                }

            assertEquals(4L, viewer.key)
            assertEquals(1, viewer.indexIn(timeline))
        }

    @Test
    fun `what another photo of the stack stands for is found while its key photo changes`() =
        runTest {
            val timeline =
                show(1, 3, 5) {
                    viewer.turnWithin(4)
                    stack(3, 2, 4, current = it)
                }

            assertEquals(4L, viewer.key)
            assertEquals(1, viewer.indexIn(timeline))
        }

    @Test
    fun `a picked stack stays picked under the photo it now shows as, not once that one left it`() =
        runTest {
            show(1, 2, 6) { stack(2, 3, 4, current = it) }
            listOf(1L, 2L, 6L).forEach(selection::toggle)

            show(1, 3, 7) { if (it == 6L) stack(7, current = 7) else stack(3, 2, 4, current = it) }

            assertEquals(setOf(1L, 3L), selection.keys)
        }

    @Test
    fun `nothing is asked while nothing is held`() =
        runTest {
            val state = PhotosState(GridState(), selection, ViewerState(), ScrollState(0))

            state.show(timelineOf(*daily(1L..3L)), { error("asked") }) { error("asked") }

            assertNull(state.viewer.key)
        }
}
