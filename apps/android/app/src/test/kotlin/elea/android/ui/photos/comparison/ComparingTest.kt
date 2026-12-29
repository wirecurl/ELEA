package elea.android.ui.photos.comparison

import androidx.compose.runtime.saveable.SaverScope
import elea.android.R
import elea.android.ui.photos.Action
import elea.android.ui.photos.Offer
import elea.android.ui.photos.daily
import elea.android.ui.photos.pickedOf
import elea.android.ui.photos.timelineOf
import elea.core.ApiException
import elea.core.Comparison
import elea.store.Stack
import elea.store.Timeline
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

class ComparingTest {
    private fun library(
        count: Int,
        flags: Map<Long, Int> = emptyMap(),
        stacks: Map<Long, Int> = emptyMap(),
    ) = timelineOf(*daily(1L..count), flags = flags, stacks = stacks)

    private fun offerFor(
        timeline: Timeline,
        vararg keys: Long,
    ) = comparisonOf(checkNotNull(pickedOf(timeline) { timeline.key(it) in keys }))

    @Test
    fun `two to twelve photos can be compared, and the menu says why others cannot`() {
        val all = library(13)
        assertEquals(Offer(Action.COMPARE), offerFor(all, 1, 2))
        assertEquals(Offer(Action.COMPARE), offerFor(all, *(1L..12L).toList().toLongArray()))
        assertEquals(
            Offer(Action.COMPARE, R.string.comparison_too_many),
            offerFor(all, *(1L..13L).toList().toLongArray()),
        )
    }

    @Test
    fun `a stack counts with all its photos`() {
        val stacks = library(2, stacks = mapOf(1L to 5, 2L to 9))
        assertEquals(Offer(Action.COMPARE), offerFor(stacks, 1))
        assertEquals(Offer(Action.COMPARE, R.string.comparison_too_many), offerFor(stacks, 1, 2))
    }

    @Test
    fun `videos do not count`() {
        val some = library(4, flags = mapOf(1L to Timeline.VIDEO, 2L to Timeline.VIDEO))
        assertNull("nothing but videos", offerFor(some, 1, 2))
        assertNull(offerFor(some, 1))
        assertEquals(Offer(Action.COMPARE, R.string.comparison_too_few), offerFor(some, 1, 3))
        assertEquals(Offer(Action.COMPARE), offerFor(some, 1, 3, 4))
    }

    @Test
    fun `similar ones are found for a single photo that is backed up`() {
        val some = library(3, flags = mapOf(2L to Timeline.PHONE))
        assertEquals(Offer(Action.COMPARE_NEARBY), offerFor(some, 1))
        assertEquals(Offer(Action.COMPARE_NEARBY, R.string.comparison_nearby_not_backed_up), offerFor(some, 2))
        assertEquals("what is only on the phone can be compared", Offer(Action.COMPARE), offerFor(some, 1, 2))
        val picked = checkNotNull(pickedOf(some) { it == 0 })
        assertNull("the server says nothing about a photo of others", comparisonOf(picked.copy(onlyInAlbum = 1)))
    }

    @Test
    fun `compares in the order of the page, a stack by all its photos and without videos`() =
        runTest {
            val shown = library(5, flags = mapOf(2L to Timeline.VIDEO), stacks = mapOf(3L to 3, 5L to 2))
            val asked = mutableListOf<Long>()
            val compared =
                toCompare(shown, setOf(5, 4, 3, 2)) {
                    asked += it
                    if (it != 3L) return@toCompare null
                    Stack(timelineOf(*daily(listOf(30L, 3L, 31L)), flags = mapOf(31L to Timeline.VIDEO)), 3, 3)
                }
            assertEquals(ToCompare(listOf(30, 3, 4, 5), videos = 2), compared)
            assertEquals("a stack that is gone is its key photo", listOf(3L, 5L), asked)
        }

    @Test
    fun `photos that are gone are not compared`() =
        runTest {
            assertEquals(ToCompare(listOf(2), videos = 0), toCompare(library(3), setOf(2, 9)) { null })
            assertEquals(R.string.comparison_too_few, obstacleFor(1))
        }

    private suspend fun reasonFor(find: suspend () -> List<Long>?) = (nearbyOf(find) as Nearby.Nothing).text

    @Test
    fun `without similar photos it says why`() =
        runTest {
            assertEquals(listOf(1L, 2L), (nearbyOf { listOf(1, 2) } as Nearby.Found).keys)
            assertEquals("only itself", R.string.comparison_nearby_none, reasonFor { listOf(1) })
            assertEquals(R.string.comparison_nearby_none, reasonFor { emptyList() })
            assertEquals("an older server", R.string.comparison_nearby_outdated, reasonFor { null })
            assertEquals(
                R.string.comparison_nearby_offline,
                reasonFor { throw ApiException.Unreachable(IOException("no route")) },
            )
            assertEquals(
                R.string.comparison_nearby_failed,
                reasonFor { throw ApiException.Refused(404, "asset_not_found", emptyList(), null, "gone") },
            )
        }

    @Test
    fun `anything else that goes wrong is not taken for an answer`() {
        assertThrows(IllegalStateException::class.java) { runTest { nearbyOf { error("broken") } } }
    }

    @Test
    fun `a comparison outlasts the end of the process`() {
        val scope = SaverScope { true }
        val all = Comparison.of(listOf(1, 2, 3), from = 2)
        val comparison = all.without(all.shown(), 3)
        val saved = with(ComparisonSaver) { scope.save(comparison) }
        assertEquals(comparison, ComparisonSaver.restore(checkNotNull(saved)))
        assertTrue("none is open", with(ComparisonSaver) { scope.save(null) } == null)
    }
}
