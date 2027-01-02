package elea.android.ui.photos.edit

import androidx.compose.runtime.snapshots.Snapshot
import elea.android.ui.photos.edit.EditHistory.Place
import elea.android.ui.photos.edit.EditHistory.Reading
import elea.core.Mask
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Subject
import elea.engine.Colour
import elea.engine.PhotoDraft
import elea.engine.Phrase
import elea.engine.Pixels
import elea.engine.Setting
import elea.store.PhotoState
import elea.store.PhotoVersion
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.async
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

private const val SHA = "abababababababababababababababababababababababababababababababab"

@OptIn(ExperimentalCoroutinesApi::class)
class EditHistoryTest {
    private val size = PhotoSize(400, 300)
    private val turned = Step(PhotoDraft.of(PhotoEdit(quarterTurns = 1), size))
    private val bright = Step(PhotoDraft(size), Colour.PLAIN.with(Setting.EXPOSURE, 1.0))

    private class Store(
        var answer: CompletableDeferred<String?>,
    ) : HistoryStore {
        var asked = 0
        var tables = 0
        var subjects = 0

        override suspend fun saved(): String? {
            asked += 1
            return answer.await()
        }

        override suspend fun table(sha256: String): ByteArray? {
            tables += 1
            return null
        }

        override suspend fun subject(name: String): FoundSubject? {
            subjects += 1
            return null
        }
    }

    private val store = Store(CompletableDeferred(entries()))
    private var photos = 0

    private fun entries(vararg entries: String) = """{"entries":[${entries.joinToString()}]}"""

    private fun edit(
        turns: Int = 0,
        adjustments: String = "{}",
    ) =
        """{"mirrored":false,"quarterTurns":$turns,"straighten":0.0,"crop":{"left":0.0,"top":0.0,"width":1.0,"height":1.0},
        "adjustments":$adjustments}"""

    private fun entry(
        id: Int,
        edit: String?,
        more: String = "",
    ) =
        """{"id":$id,"action":"edited","edit":$edit,"createdAt":"2026-05-01T10:00:00Z","author":{"id":"a","name":"Mia"}$more}"""

    private fun TestScope.history(state: EditorState) =
        EditHistory(state, store, 8, StandardTestDispatcher(testScheduler)) {
            photos += 1
            Pixels(40, 30, ByteArray(40 * 30 * 4) { if (it % 4 == 3) -1 else 90 })
        }

    private fun TestScope.read(history: EditHistory) {
        backgroundScope.launch { history.read() }
        settle()
    }

    private fun TestScope.settle() {
        runCurrent()
        Snapshot.sendApplyNotifications()
    }

    private val EditHistory.places get() = rows.map { it.place }
    private val EditHistory.current get() = rows.filter { it.isCurrent }.map { it.place }

    @Test
    fun `a photo never edited has its original alone, and the steps since`() =
        runTest {
            val state = EditorState(Step(PhotoDraft(size)))
            val history = history(state)
            assertEquals("until the server has told", emptyList<Place>(), history.places)
            read(history)
            assertEquals(listOf(Place.Original), history.places)
            assertEquals(listOf(Place.Original), history.current)

            state.change(turned)
            state.change(bright)
            assertEquals(listOf(Place.Since(2), Place.Since(1), Place.Original), history.places)
            assertEquals(listOf(Place.Since(2)), history.current)
            assertEquals(listOf(Phrase.Turned), history.rows[1].words?.phrases)

            history.goTo(history.rows[1])
            assertEquals(turned.draft.edit, state.draft.edit)
            assertEquals("going back lists nothing new", 3, history.rows.size)
            assertEquals(listOf(Place.Since(1)), history.current)
        }

    @Test
    fun `a saved edit is gone back to in a step that an undo takes back`() =
        runTest {
            store.answer =
                CompletableDeferred(
                    entries(entry(1, edit(turns = 1)), entry(2, edit(adjustments = """{"exposure":1.0}"""))),
                )
            val state = EditorState(bright)
            val history = history(state)
            read(history)
            assertEquals(listOf(Place.Saved(1), Place.Saved(0), Place.Original), history.places)
            assertEquals("what it was opened with", listOf(Place.Saved(1)), history.current)
            assertEquals("Mia", history.rows[0].version?.author)

            history.goTo(history.rows[1])
            assertEquals(turned.draft.edit to Colour.PLAIN, state.draft.edit to state.colour)
            assertEquals(listOf(Place.Since(1)), history.current)
            assertEquals("the versions stay", 3, history.rows.count { it.isSaved })
            state.undo()
            assertEquals(listOf(Place.Saved(1)), history.current)

            history.goTo(history.rows.last())
            assertTrue(state.isOriginal)
            assertTrue(state.isChanged)
            val trail = state.trail
            history.goTo(history.rows.first { it.isCurrent })
            assertSame("it shows already", trail, state.trail)
        }

    @Test
    fun `an edit made elsewhere meanwhile is listed next to what the photo was opened with`() =
        runTest {
            store.answer = CompletableDeferred(entries(entry(1, edit(turns = 1)), entry(2, edit(turns = 2))))
            val history = history(EditorState(turned))
            read(history)
            assertEquals(listOf(Place.Since(0), Place.Saved(1), Place.Saved(0), Place.Original), history.places)
            assertNull(history.rows[0].words)
            assertEquals(listOf(Place.Since(0)), history.current)
        }

    @Test
    fun `without the server there are the steps, until it is back`() =
        runTest {
            store.answer = CompletableDeferred(value = null)
            val state = EditorState(turned)
            state.change(bright)
            val history = history(state)
            read(history)
            assertEquals(Reading.FAILED, history.reading)
            assertEquals(listOf(Place.Since(1), Place.Since(0)), history.places)

            store.answer = CompletableDeferred("""{"entries":7}""")
            read(history)
            assertEquals("what it says is no history", Reading.FAILED, history.reading)

            store.answer = CompletableDeferred(entries(entry(1, edit(turns = 1))))
            read(history)
            assertEquals(Reading.DONE, history.reading)
            assertEquals(listOf(Place.Since(1), Place.Saved(0), Place.Original), history.places)
            read(history)
            assertEquals("once is enough", 3, store.asked)
        }

    @Test
    fun `the steps on the way to a version show when asked for`() =
        runTest {
            val steps = ""","steps":[{"edit":${edit(turns = 1)}},{"edit":${edit(turns = 2)}}]"""
            store.answer = CompletableDeferred(entries(entry(1, edit(turns = 2), steps)))
            val state = EditorState(Step(PhotoDraft.of(PhotoEdit(quarterTurns = 2), size)))
            val history = history(state)
            read(history)
            val version = checkNotNull(history.rows[0].version)
            assertEquals(2, version.steps.size)
            history.toggle(version)
            assertEquals(
                listOf(Place.Saved(0), Place.Saved(0, 1), Place.Saved(0, 0), Place.Original),
                history.places,
            )
            assertEquals(listOf(Place.Saved(0)), history.current)
            history.goTo(history.rows[2])
            assertEquals(1, state.draft.quarterTurns)
            history.toggle(version)
            assertEquals(2, history.rows.count { it.isSaved })
        }

    @Test
    fun `what only a later app knows is listed, but cannot be gone back to`() =
        runTest {
            store.answer =
                CompletableDeferred(
                    entries(
                        entry(1, edit().replace("{\"mirrored", "{\"glow\":2,\"mirrored")),
                        entry(2, edit(turns = 1)),
                    ),
                )
            val state = EditorState(turned)
            val history = history(state)
            read(history)
            val row = history.rows.single { it.place == Place.Saved(0) }
            assertFalse(row.isKnown)
            history.goTo(row)
            assertFalse(state.canUndo)
            assertNull(history.tile(row))
        }

    @Test
    fun `tiles are drawn once, and not without the table of an imported look`() =
        runTest {
            val swap = """{"look":{"name":"Swap","lut":"$SHA","strength":100.0}}"""
            store.answer = CompletableDeferred(entries(entry(1, edit(adjustments = swap)), entry(2, edit(turns = 1))))
            val history = history(EditorState(turned))
            read(history)
            val (newest, gone) = history.rows
            val tile = checkNotNull(history.tile(newest))
            assertEquals(8 to 8, tile.width to tile.height)
            assertSame(tile, history.tile(newest))
            assertNull(history.tile(gone))
            assertEquals(1 to 1, photos to store.tables)
            assertEquals(0, store.subjects)
            history.goTo(gone)
            assertEquals("it can be gone back to all the same", listOf(Place.Since(1)), history.current)
        }

    @Test
    fun `a tile is not drawn without the subject of its masks`() =
        runTest {
            val mask = Mask(subject = Subject(SHA), adjustments = mapOf("exposure" to 1.0))
            store.answer = CompletableDeferred(entries())
            val history = history(EditorState(bright.copy(masks = listOf(mask))))
            read(history)
            assertNull(history.tile(history.rows.first()))
            assertEquals(1, store.subjects)
        }

    @Test
    fun `a long history stays quick enough to scroll`() =
        runTest {
            val many = (1..500).map { entry(it, edit(turns = it % 4, adjustments = """{"tint":${it % 90}.0}""")) }
            store.answer = CompletableDeferred(entries(*many.toTypedArray()))
            val state = EditorState(Step(PhotoDraft(size)))
            repeat(300) { state.change(state.draft.turned(1)) }
            val history = history(state)
            read(history)
            assertEquals("199 steps, what it was opened with, 500 versions and the original", 701, history.rows.size)
            assertEquals(history.places.size, history.places.toSet().size)
            history.rows.take(70).forEach { assertNotNull(history.tile(it)) }
        }

    @Test
    fun `an answer that comes once it is closed is let go`() =
        runTest {
            store.answer = CompletableDeferred()
            val history = history(EditorState(turned))
            read(history)
            history.close()
            settle()
            store.answer.complete(entries(entry(1, edit())))
            settle()
            assertEquals(Reading.FAILED, history.reading)
            assertNull(history.tile(history.rows.first()))
        }

    @Test
    fun `what is kept has its name, wherever it is in the history`() =
        runTest {
            val later = edit(turns = 3).replace("{\"mirrored", "{\"glow\":2,\"mirrored")
            store.answer =
                CompletableDeferred(
                    entries(
                        entry(1, edit(turns = 1)),
                        entry(2, edit(turns = 2)),
                        entry(3, later, ""","version":"Glowing""""),
                        entry(4, edit(turns = 1)),
                        entry(5, edit()),
                        entry(6, later),
                    ),
                )
            val history = history(EditorState(turned))
            val upright = PhotoVersion("Upright", PhotoState(PhotoEdit(quarterTurns = 1), "{}"), isShown = true)
            val glowing = PhotoVersion("Glowing", PhotoState(PhotoEdit(quarterTurns = 3), "{}"), isShown = false)

            suspend fun names(vararg versions: PhotoVersion): List<String?> {
                history.name(versions.toList())
                return history.rows.filter { it.version != null }.map { it.kept?.name }
            }
            assertEquals("nothing is known yet", emptyList<String?>(), names(upright))
            read(history)
            assertTrue(history.rows.none { it.canKeep })

            val result = async { names(upright, glowing) }
            settle()
            assertEquals(listOf(null, null, "Upright", "Glowing", null, "Upright"), result.await())
            assertEquals(
                "neither the original nor what only a later app knows",
                listOf(4L, 2L, 1L),
                history.rows.filter { it.canKeep }.map { it.version?.id },
            )
            assertEquals(upright.state, history.stateOf(Place.Saved(0)))

            val since = async { names(upright.copy(name = "Straight")) }
            settle()
            assertEquals(listOf(null, null, "Straight", null, null, "Straight"), since.await())
        }
}
