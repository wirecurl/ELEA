package elea.android.ui.space

import androidx.compose.runtime.saveable.SaverScope
import elea.android.ui.photos.daily
import elea.android.ui.photos.timelineOf
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Test

class PicksTest {
    private fun Picks.reopened(): Picks {
        val saved = with(Picks.Saver) { SaverScope { true }.save(this@reopened) }
        return checkNotNull(Picks.Saver.restore(checkNotNull(saved)))
    }

    @Test
    fun `picks all that is offered`() =
        runTest {
            val picks = Picks()
            picks.show(timelineOf(*daily(1L..3L)))
            assertEquals(setOf(1L, 2L, 3L), picks.selection.keys)
        }

    @Test
    fun `what was left out stays so when other photos are offered`() =
        runTest {
            val picks = Picks()
            picks.show(timelineOf(*daily(1L..3L)))
            picks.selection.toggle(2L)
            picks.show(timelineOf(*daily(3L..5L)))
            assertEquals("new ones are picked", setOf(3L, 4L, 5L), picks.selection.keys)
            picks.show(timelineOf(*daily(1L..5L)))
            assertEquals("and it is known when it comes back", setOf(1L, 3L, 4L, 5L), picks.selection.keys)
            picks.selection.toggle(2L)
            picks.show(timelineOf(*daily(1L..2L)))
            assertEquals("until it is picked again", setOf(1L, 2L), picks.selection.keys)
        }

    @Test
    fun `what was left out outlasts the app`() =
        runTest {
            val picks = Picks()
            picks.show(timelineOf(*daily(1L..3L)))
            picks.selection.toggle(2L)
            val reopened = picks.reopened()
            assertEquals("nothing is picked before it shows", emptySet<Long>(), reopened.selection.keys)
            // Ended once more before anything showed.
            val again = reopened.reopened()
            again.show(timelineOf(*daily(1L..3L)))
            assertEquals(setOf(1L, 3L), again.selection.keys)
        }

    @Test
    fun `rather picks nothing than what was left out when that was too much to keep`() =
        runTest {
            val all = timelineOf(*daily(1L..6_000L))
            val picks = Picks()
            picks.show(all)
            picks.selection.toggle(all, 0..5_500)
            val reopened = picks.reopened()
            reopened.show(all)
            assertEquals(emptySet<Long>(), reopened.selection.keys)
        }
}
