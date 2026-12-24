package elea.android.ui.photos.edit

import elea.core.PhotoEdit
import elea.engine.Colour
import elea.engine.Setting
import elea.store.EditChange
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PhotoEditsTest {
    private val turned = PhotoEdit(quarterTurns = 1)
    private val brighter = Colour.PLAIN.with(Setting.EXPOSURE, 1.0)

    private class Store : EditStore {
        val done = mutableListOf<String>()
        var changes = true
        var drawing = CompletableDeferred(Unit)

        override suspend fun edit(
            change: EditChange,
            keys: LongArray,
        ): Pair<Int, suspend () -> Unit>? {
            val what = "$change of ${keys.toList()}"
            done += what
            return if (changes) keys.size to suspend { done += "undo $what" } else null
        }

        override suspend fun draw(key: Long) {
            drawing.await()
            done += "draw $key"
        }
    }

    private val store = Store()
    private val told = mutableListOf<EditMade>()

    private fun TestScope.edits() =
        PhotoEdits(store, backgroundScope).also { edits ->
            backgroundScope.launch { edits.made.collect { told += it } }
        }

    @Test
    fun `turning is told with how many it was, and can be undone`() =
        runTest {
            val edits = edits()
            edits.turn(-1, longArrayOf(1, 2))
            runCurrent()
            assertEquals(listOf(Edited.TURNED to 2), told.map { it.what to it.count })
            edits.undo(told.single())
            runCurrent()
            assertEquals(listOf("Turn(quarters=-1) of [1, 2]", "undo Turn(quarters=-1) of [1, 2]"), store.done)
        }

    @Test
    fun `what changed nothing is not told`() =
        runTest {
            store.changes = false
            val edits = edits()
            edits.reset(longArrayOf(1))
            edits.save(1, turned, Colour.PLAIN)
            runCurrent()
            assertEquals(emptyList<EditMade>(), told)
            assertFalse("the editor closes all the same", edits.isSaving)
        }

    @Test
    fun `saving lasts until there is a picture, and is told then`() =
        runTest {
            store.drawing = CompletableDeferred()
            val edits = edits()
            edits.save(1, turned, Colour.PLAIN)
            assertTrue(edits.isSaving)
            edits.save(1, PhotoEdit.NONE, Colour.PLAIN)
            runCurrent()
            assertEquals(
                "a second tap is not another edit",
                listOf("${EditChange.Set(turned, "{}")} of [1]"),
                store.done,
            )
            assertEquals(emptyList<EditMade>(), told)

            store.drawing.complete(Unit)
            runCurrent()
            assertFalse(edits.isSaving)
            assertEquals(listOf(Edited.SAVED), told.map { it.what })
        }

    @Test
    fun `saving a photo as its file is goes back to the original`() =
        runTest {
            val edits = edits()
            edits.save(1, PhotoEdit.NONE, Colour.PLAIN)
            edits.reset(longArrayOf(2))
            runCurrent()
            assertEquals(listOf(Edited.RESET, Edited.RESET), told.map { it.what })
        }

    @Test
    fun `a photo whose light and colour stay is not the original again`() =
        runTest {
            edits().save(1, PhotoEdit.NONE, brighter)
            runCurrent()
            assertEquals(listOf(Edited.SAVED), told.map { it.what })
        }
}
