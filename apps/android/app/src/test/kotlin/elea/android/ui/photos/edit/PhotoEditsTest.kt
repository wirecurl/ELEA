package elea.android.ui.photos.edit

import elea.core.Mask
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Subject
import elea.core.SubjectKind
import elea.core.VideoTrim
import elea.engine.Cells
import elea.engine.Colour
import elea.engine.PhotoDraft
import elea.engine.Setting
import elea.store.EditChange
import elea.store.PhotoState
import elea.store.VersionChange
import elea.store.VersionNames
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import okio.ByteString.Companion.toByteString
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class PhotoEditsTest {
    private val turned = PhotoEdit(quarterTurns = 1)
    private val brighter = Colour.PLAIN.with(Setting.EXPOSURE, 1.0)

    /** From a photo turned the other way to [edit] and [colour]. */
    private fun trail(
        edit: PhotoEdit,
        colour: Colour = Colour.PLAIN,
    ): Trail {
        val (from, to) = listOf(PhotoEdit(quarterTurns = 3), edit).map { PhotoDraft.of(it, PhotoSize(400, 300)) }
        return Trail(Step(from)).with(Step(to, colour))
    }

    private class Store : EditStore {
        val done = mutableListOf<String>()
        var changes = true
        var isPossible = true
        var hasColour = true
        var pastes: Int? = 3
        var drawing = CompletableDeferred(Unit)

        override suspend fun edit(
            change: EditChange,
            keys: LongArray,
        ): Pair<Int, suspend () -> Unit>? {
            val what = "$change of ${keys.toList()}"
            done += what
            return made(keys.size) { done += "undo $what" }
        }

        private fun made(
            count: Int,
            undo: suspend () -> Unit,
        ) = if (isPossible) (if (changes) count else 0) to undo else null

        override suspend fun copyColour(keys: LongArray): Boolean = hasColour.also { done += "copy ${keys.toList()}" }

        override suspend fun pasteColour(keys: LongArray): Pair<Int, suspend () -> Unit>? =
            pastes?.let { it to suspend { done += "undo paste into ${keys.toList()}" } }

        override suspend fun trim(
            key: Long,
            part: VideoTrim?,
        ): Pair<Int, suspend () -> Unit>? {
            drawing.await()
            done += "trim $key to $part"
            return made(1) { done += "undo trim of $key" }
        }

        override suspend fun change(
            change: VersionChange,
            key: Long,
        ): Boolean = isPossible.also { done += "$change of $key" }

        override suspend fun draw(key: Long) {
            drawing.await()
            done += "draw $key"
        }
    }

    private val store = Store()
    private val told = mutableListOf<EditMade>()

    private fun TestScope.edits() =
        PhotoEdits(store, backgroundScope, StandardTestDispatcher(testScheduler)).also { edits ->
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
    fun `a trim is told once it is saved, and can be undone`() =
        runTest {
            val edits = edits()
            store.drawing = CompletableDeferred()
            edits.trim(7, VideoTrim(0, 5_000))
            edits.trim(7, part = null)
            runCurrent()
            assertTrue(edits.isSaving)
            assertEquals(0, edits.saves)
            store.drawing.complete(Unit)
            runCurrent()
            assertFalse(edits.isSaving)
            assertEquals("the editor closes", 1, edits.saves)
            edits.undo(told.single())
            runCurrent()
            assertEquals(
                "one at a time",
                listOf("trim 7 to VideoTrim(startMs=0, endMs=5000)", "undo trim of 7"),
                store.done,
            )
            edits.trim(7, part = null)
            store.changes = false
            runCurrent()
            edits.trim(7, part = null)
            runCurrent()
            assertEquals("nothing is told of no change", listOf(Edited.TRIMMED), told.map { it.what })
            assertEquals("but it was saved", 3, edits.saves)
            assertFalse(edits.isSaving)
        }

    @Test
    fun `what was done elsewhere is told and undone like the edits made here`() =
        runTest {
            val edits = edits()
            var isUndone = false
            edits.tell(EditMade(Edited.STYLED, 3) { isUndone = true })
            edits.tell(EditMade(Edited.UNCHANGED))
            runCurrent()
            assertEquals(listOf(Edited.STYLED to 3, Edited.UNCHANGED to 0), told.map { it.what to it.count })
            told.asReversed().forEach(edits::undo)
            runCurrent()
            assertTrue(isUndone)
        }

    @Test
    fun `copying light and colour is told, also when there are none`() =
        runTest {
            val edits = edits()
            edits.copyColour(longArrayOf(1))
            runCurrent()
            store.hasColour = false
            edits.copyColour(longArrayOf(2))
            runCurrent()
            assertEquals(listOf(Edited.COPIED, Edited.NO_COLOUR), told.map { it.what })
            assertEquals(listOf(null, null), told.map { it.undo })
            assertEquals(listOf("copy [1]", "copy [2]"), store.done)
        }

    @Test
    fun `pasting light and colour is told with how many it was, and can be undone`() =
        runTest {
            val edits = edits()
            edits.pasteColour(longArrayOf(1, 2, 3))
            runCurrent()
            edits.undo(told.single())
            store.pastes = 0
            edits.pasteColour(longArrayOf(4))
            runCurrent()
            assertEquals(listOf(Edited.STYLED to 3, Edited.UNCHANGED to 0), told.map { it.what to it.count })
            assertEquals("nothing to take back", null, told.last().undo)
            assertEquals(listOf("undo paste into [1, 2, 3]"), store.done)

            store.pastes = null
            edits.pasteColour(longArrayOf(5))
            runCurrent()
            assertEquals("why it failed is told elsewhere", 2, told.size)
        }

    @Test
    fun `what changed nothing is not told`() =
        runTest {
            store.changes = false
            val edits = edits()
            edits.reset(longArrayOf(1))
            edits.save(1, trail(turned))
            runCurrent()
            assertEquals(emptyList<EditMade>(), told)
            assertFalse(edits.isSaving)
            assertEquals("the editor closes all the same", 1, edits.saves)
        }

    @Test
    fun `saving lasts until there is a picture, and is told then`() =
        runTest {
            store.drawing = CompletableDeferred()
            val edits = edits()
            edits.save(1, trail(turned))
            assertTrue(edits.isSaving)
            edits.save(1, trail(PhotoEdit.NONE))
            runCurrent()
            assertEquals(
                "a second tap is not another edit",
                listOf("${EditChange.Set(turned, "{}", steps = trail(turned).toSend(), from = "{}")} of [1]"),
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
            edits.save(1, trail(PhotoEdit.NONE))
            edits.reset(longArrayOf(2))
            runCurrent()
            assertEquals(listOf(Edited.RESET, Edited.RESET), told.map { it.what })
        }

    @Test
    fun `a photo whose light and colour stay is not the original again`() =
        runTest {
            edits().save(1, trail(PhotoEdit.NONE, brighter))
            runCurrent()
            assertEquals(listOf(Edited.SAVED), told.map { it.what })
        }

    @Test
    fun `saving as a version says its name, and gives one to what was before`() =
        runTest {
            val edits = edits()
            edits.save(1, trail(turned), VersionNames("Upright", "Version 1"))
            runCurrent()
            val steps = trail(turned).toSend()
            val names = VersionNames("Upright", "Version 1")
            val change = EditChange.Set(turned, "{}", steps = steps, keep = names, from = "{}")
            assertEquals(listOf("$change of [1]", "draw 1"), store.done)
            assertEquals(listOf(Edited.SAVED_AS to "Upright"), told.map { it.what to it.name })
            assertNotNull(told.single().undo)
        }

    @Test
    fun `the maps of subjects are saved with the masks that are of them`() =
        runTest {
            val edits = edits()
            val names = listOf("0a", "0b", "0c").map { it.repeat(32) }
            val masks = listOf(Mask(subject = Subject(names[0])), Mask(subject = Subject(names[1], SubjectKind.SKY)))
            val trail = trail(PhotoEdit.NONE).with(Step(PhotoDraft(PhotoSize(400, 300)), masks = masks))
            val found =
                names.mapIndexed { at, name -> FoundSubject(name, byteArrayOf(at.toByte()), Cells(1, ByteArray(1))) }
            edits.save(1, trail, subjects = found)
            runCurrent()
            val maps = found.take(2).map { it.content.toByteString() }
            val change = EditChange.Set(PhotoEdit.NONE, "{}", masks, steps = trail.toSend(), maps = maps, from = "{}")
            assertEquals("but not one that was looked at only", listOf("$change of [1]", "draw 1"), store.done)
        }

    @Test
    fun `saving tells with which light and colour the photo was opened`() =
        runTest {
            val hazy = Colour.of("""{"adjustments":{"haze":3}}""")
            val trail =
                Trail(Step(PhotoDraft(PhotoSize(400, 300)), hazy)).let { it.with(it.shown.copy(colour = brighter)) }
            edits().save(1, trail)
            runCurrent()
            val change = EditChange.Set(PhotoEdit.NONE, brighter.text, steps = trail.toSend(), from = hazy.text)
            assertEquals("$change of [1]", store.done.first())
            assertTrue(hazy.text, "haze" in hazy.text)
        }

    @Test
    fun `a photo left as it is gets the name alone`() =
        runTest {
            val edits = edits()
            val trail = Trail(Step(PhotoDraft.of(turned, PhotoSize(400, 300)), brighter))
            edits.save(1, trail, VersionNames("Upright"))
            runCurrent()
            val state = PhotoState(turned, brighter.text)
            assertEquals(listOf("${VersionChange.Keep("Upright", state)} of 1"), store.done)
            assertEquals(listOf(Edited.SAVED_AS to "Upright"), told.map { it.what to it.name })
            assertNull("there is no edit to take back", told.single().undo)
            assertEquals("the editor closes", 1, edits.saves)
        }

    @Test
    fun `what was refused leaves the editor open, and can be saved again`() =
        runTest {
            store.isPossible = false
            val edits = edits()
            val asItWas = Trail(Step(PhotoDraft.of(turned, PhotoSize(400, 300)), brighter))
            val saves =
                listOf(
                    { edits.save(1, trail(turned)) },
                    { edits.save(1, trail(turned), VersionNames("Upright", "Version 1")) },
                    { edits.save(1, asItWas, VersionNames("Upright")) },
                    { edits.trim(1, VideoTrim(0, 5_000)) },
                )
            for (save in saves) {
                save()
                runCurrent()
                assertFalse(edits.isSaving)
            }
            assertEquals("why it failed is told elsewhere", emptyList<EditMade>(), told)
            assertEquals(0, edits.saves)
            assertFalse("nothing new to draw", "draw 1" in store.done)

            store.isPossible = true
            saves.forEach {
                it()
                runCurrent()
            }
            assertEquals(4, edits.saves)
        }

    @Test
    fun `a chosen version is an edit like any other, and the original takes it away`() =
        runTest {
            val edits = edits()
            edits.show(1, PhotoState(turned, brighter.text), "Upright")
            edits.show(1, PhotoState.ORIGINAL, "a second tap")
            runCurrent()
            edits.show(1, PhotoState.ORIGINAL, "Original")
            runCurrent()
            assertEquals(
                listOf(
                    "${EditChange.Set(turned, brighter.text)} of [1]",
                    "draw 1",
                    "${EditChange.Reset} of [1]",
                    "draw 1",
                ),
                store.done,
            )
            assertEquals(listOf("Upright", "Original"), told.map { it.name })
            assertEquals(setOf(Edited.SHOWN), told.map { it.what }.toSet())
            edits.undo(told.first())
            runCurrent()
            assertEquals("undo ${EditChange.Set(turned, brighter.text)} of [1]", store.done.last())
        }

    @Test
    fun `a dropped version can be kept again with what it showed`() =
        runTest {
            val edits = edits()
            val state = PhotoState(turned, "{}")
            edits.keep(1, "a", state)
            edits.drop(1, "a", state)
            runCurrent()
            assertEquals(listOf(Edited.KEPT to "a", Edited.DROPPED to "a"), told.map { it.what to it.name })
            edits.undo(told.last())
            runCurrent()
            val keep = "${VersionChange.Keep("a", state)} of 1"
            assertEquals(listOf(keep, "${VersionChange.Drop("a")} of 1", keep), store.done)
        }

    @Test
    fun `another name is only followed once it is there`() =
        runTest {
            val edits = edits()
            var renamed = 0
            edits.rename(1, "a", "b") { renamed += 1 }
            runCurrent()
            store.isPossible = false
            edits.rename(1, "b", "c") { renamed += 1 }
            edits.drop(1, "b", PhotoState(turned, "{}"))
            edits.keep(1, "d")
            runCurrent()
            assertEquals(1, renamed)
            assertEquals("what did not happen is not told", emptyList<EditMade>(), told)
        }
}
