package elea.android.ui.photos

import elea.media.MediaKey
import elea.media.MediaKind
import elea.store.HidingFacts
import elea.store.PhoneMedia
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class HidingsTest {
    private class Store : HidingStore {
        val done = mutableListOf<String>()
        var facts = CompletableDeferred(HidingFacts(along = 0, inSharedLibrary = 0, longArrayOf(), leavingAlbums = 0))
        var moves = true
        var hides = true
        var copies = 0
        var safe = 0
        var deletable = CompletableDeferred(emptyList<PhoneMedia>())

        override suspend fun facts(keys: LongArray) = facts.await()

        override suspend fun moveHome(keys: LongArray): Boolean = moves.also { done += "move ${keys.toList()}" }

        override suspend fun hide(keys: LongArray): Hidden? {
            done += "hide ${keys.toList()}"
            if (!hides) return null
            return object : Hidden {
                override val copies = this@Store.copies

                override suspend fun safe() = this@Store.safe.also { done += "ask the server" }

                override suspend fun deletable() = this@Store.deletable.await()

                override suspend fun undo() {
                    done += "undo ${keys.toList()}"
                }
            }
        }
    }

    private val store = Store()
    private val told = mutableListOf<HideMade>()

    private fun TestScope.hidings(canDelete: Boolean = true) =
        Hidings(store, canDelete, backgroundScope).also { hidings ->
            backgroundScope.launch { hidings.made.collect { told += it } }
        }

    private fun files(count: Int) =
        List(count) { PhoneMedia(MediaKey("external_primary", it.toLong()), MediaKind.PHOTO) }

    private fun TestScope.hide(
        hidings: Hidings,
        move: Boolean = false,
    ) {
        hidings.ask(longArrayOf(1, 2))
        runCurrent()
        hidings.confirm(move)
        runCurrent()
    }

    @Test
    fun `nothing is hidden before it is known what that comes to`() =
        runTest {
            val known = store.facts.await()
            store.facts = CompletableDeferred()
            val hidings = hidings()
            hidings.ask(longArrayOf(1, 2))
            runCurrent()
            assertNull(checkNotNull(hidings.question).facts)
            hidings.confirm(move = false)
            runCurrent()
            assertNotNull(hidings.question)
            assertEquals(emptyList<String>(), store.done)

            store.facts.complete(known)
            runCurrent()
            hidings.confirm(move = false)
            runCurrent()
            assertNull(hidings.question)
            assertEquals(listOf("hide [1, 2]"), store.done)
        }

    @Test
    fun `what is hidden is told with what went along, and can be undone`() =
        runTest {
            store.facts = CompletableDeferred(HidingFacts(3, 0, longArrayOf(), leavingAlbums = null))
            val hidings = hidings()
            hide(hidings)
            assertEquals(listOf(5 to false), told.map { it.many to it.staysOnPhone })
            hidings.undo(told.single())
            runCurrent()
            assertEquals(listOf("hide [1, 2]", "undo [1, 2]"), store.done)
        }

    @Test
    fun `it moves out of the shared library first, and stays seen when it cannot`() =
        runTest {
            store.facts = CompletableDeferred(HidingFacts(0, 2, longArrayOf(2), leavingAlbums = 0))
            val hidings = hidings()
            hide(hidings, move = true)
            assertEquals(listOf("move [2]", "hide [1, 2]"), store.done)
            store.moves = false
            hide(hidings, move = true)
            assertEquals(listOf("move [2]", "hide [1, 2]", "move [2]"), store.done)
            assertEquals(1, told.size)
        }

    @Test
    fun `nothing is told when nothing was hidden`() =
        runTest {
            store.hides = false
            hide(hidings())
            assertEquals(emptyList<HideMade>(), told)
        }

    @Test
    fun `says that the gallery still has it when that cannot be offered for deletion`() =
        runTest {
            store.copies = 1
            hide(hidings())
            store.safe = 1
            hide(hidings(canDelete = false))
            assertEquals(listOf(true, true), told.map { it.staysOnPhone })
            assertEquals("Android 10 needs no server for that", 1, store.done.count { it == "ask the server" })
        }

    @Test
    fun `the files of the gallery are read once the user wants them deleted, then Android asks, then it is told`() =
        runTest {
            store.copies = 3
            store.safe = 2
            store.deletable = CompletableDeferred()
            val hidings = hidings()
            hide(hidings)
            val offer = checkNotNull(hidings.copies)
            assertEquals(2, offer.files)
            assertFalse(offer.isChecking)
            offer.delete()
            runCurrent()
            assertTrue(offer.isChecking)
            store.deletable.complete(files(2))
            runCurrent()
            assertNull(hidings.copies)
            assertEquals(files(2), hidings.deletion?.files)

            hidings.shown()
            assertNull(hidings.deletion)
            assertEquals(emptyList<HideMade>(), told)
            hidings.answered(agreed = true)
            runCurrent()
            assertEquals(listOf(false), told.map { it.staysOnPhone })
        }

    @Test
    fun `the files stay when the user wants that, also while they are read`() =
        runTest {
            store.copies = 1
            store.safe = 1
            store.deletable = CompletableDeferred()
            val hidings = hidings()
            hide(hidings)
            checkNotNull(hidings.copies).keep()
            runCurrent()
            hide(hidings)
            checkNotNull(hidings.copies).run {
                delete()
                runCurrent()
                keep()
            }
            runCurrent()
            assertNull(hidings.copies)
            assertEquals("the user knows", listOf(false, false), told.map { it.staysOnPhone })
            store.deletable.complete(files(1))
            runCurrent()
            assertNull(hidings.deletion)
        }

    @Test
    fun `files that are something else by now stay, and that is said`() =
        runTest {
            store.copies = 1
            store.safe = 1
            val hidings = hidings()
            hide(hidings)
            checkNotNull(hidings.copies).delete()
            runCurrent()
            assertNull(hidings.deletion)
            assertEquals(listOf(true), told.map { it.staysOnPhone })
        }

    @Test
    fun `Android is asked about no more than it takes at a time, and no further after a no`() =
        runTest {
            store.copies = 4500
            store.safe = 4500
            store.deletable = CompletableDeferred(files(4500))
            val hidings = hidings()
            hide(hidings)
            checkNotNull(hidings.copies).delete()
            runCurrent()
            assertEquals(2000, hidings.deletion?.files?.size)
            hidings.shown()
            hidings.answered(agreed = true)
            runCurrent()
            assertEquals(
                2000L,
                hidings.deletion
                    ?.files
                    ?.first()
                    ?.key
                    ?.id,
            )
            hidings.shown()
            hidings.answered(agreed = false)
            runCurrent()
            assertNull(hidings.deletion)
            assertEquals(1, told.size)
        }
}
