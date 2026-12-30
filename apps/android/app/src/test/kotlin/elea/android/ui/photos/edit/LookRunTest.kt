package elea.android.ui.photos.edit

import elea.core.Mask
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.engine.Colour
import elea.engine.Pattern
import elea.engine.Pixels
import elea.engine.Setting
import elea.store.Restyled
import elea.store.Stylable
import elea.store.Unstyled
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val SHA = "abababababababababababababababababababababababababababababababab"

@OptIn(ExperimentalCoroutinesApi::class)
class LookRunTest {
    private fun patternOf(
        adjustments: String,
        more: String = "",
    ): Pattern =
        checkNotNull(
            Colour
                .of("""{"adjustments":$adjustments,"style":{"adjustments":$adjustments,"strength":100.0$more}}""")
                .pattern,
        )

    private val contrast = """{"contrast":20.0}"""
    private val warm = patternOf(contrast)
    private val exact = patternOf(contrast, ""","exact":true""")
    private val swap = patternOf("""{"look":{"name":"Swap","lut":"$SHA","strength":100.0}}""")

    private class Store : LookRunStore {
        override val editing = 12
        var masks = emptyList<Mask>()
        val gone = HashSet<Long>()
        val problems = HashMap<Long, Unfit>()
        var stylable: (LongArray) -> Stylable = { Stylable(it.toList(), videos = 0, later = 0) }
        var looking = CompletableDeferred(Unit)
        var saving = CompletableDeferred(Unit)
        var canSave = true

        /** Those somebody edits while the first try is saved. */
        var overtaken = emptyList<Long>()
        val asked = mutableListOf<Pair<Long, Boolean>>()
        val tables = mutableListOf<Boolean>()
        var most = 0
        private var open = 0

        /** The keys of each edit that is there, and what each of the photos became. */
        val saved = LinkedHashMap<List<Long>, List<Colour>>()
        val undone = mutableListOf<List<Long>>()

        override suspend fun stylable(keys: LongArray) = stylable.invoke(keys)

        override suspend fun unstyled(key: Long) =
            Unstyled(key, PhotoEdit.NONE, """{"adjustments":{"tint":$key.0}}""", PhotoSize(400, 300), masks)
                .takeIf { key !in gone }

        override suspend fun thumbnail(
            key: Long,
            fetch: Boolean,
        ): Found<Pixels> {
            asked += key to fetch
            open += 1
            most = maxOf(most, open)
            looking.await()
            open -= 1
            val problem = problems[key]
            return if (problem == null) {
                Found(Pixels(8, 6, ByteArray(8 * 6 * 4) { if (it % 4 == 3) -1 else 90 }), null)
            } else {
                Found(null, problem)
            }
        }

        override suspend fun table(
            sha256: String,
            fetch: Boolean,
        ): Found<ByteArray> {
            tables += fetch
            return Found(null, Unfit.OFFLINE)
        }

        override suspend fun restyle(
            photos: List<Restyled>,
            style: String,
        ): Saved? {
            saving.await()
            if (!canSave) return null
            if (overtaken.isNotEmpty()) return Saved.Overtaken(overtaken).also { overtaken = emptyList() }
            val keys = photos.map { it.before.key }
            if (keys.isEmpty()) return Saved.Done(null)
            saved[keys] = photos.map { Colour.of(it.colour) }
            return Saved.Done(
                keys.size to
                    suspend {
                        saved -= keys
                        undone += keys
                    },
            )
        }
    }

    private val store = Store()
    private val told = mutableListOf<EditMade>()

    private fun TestScope.run() =
        LookRun(store, told::add, backgroundScope, StandardTestDispatcher(testScheduler, "desk"))

    private fun TestScope.asked(vararg keys: Long): LookRun =
        run().also {
            it.ask(keys)
            runCurrent()
        }

    private fun LookRun.lay(
        pattern: Pattern,
        scope: TestScope,
    ) {
        start(pattern)
        scope.runCurrent()
    }

    @Test
    fun `an exposure of a look changes light as those of the masks of each photo do`() =
        runTest {
            val new = "\"process\":2"
            val dark = patternOf("""{"exposure":-1.0,$new}""", ",\"exact\":true")
            asked(1).lay(dark, this)
            store.masks = listOf(Mask(adjustments = mapOf("exposure" to 0.5)))
            asked(2).lay(dark, this)
            assertEquals(listOf(true, false), store.saved.values.map { new in it.single().adjustments })
        }

    @Test
    fun `each photo gets the look on its own light, all are saved at once and undone at once`() =
        runTest {
            val run = asked(1, 2, 3)
            assertEquals(3, run.count)
            run.lay(warm, this)
            assertNull("the page is closed", run.question)
            assertFalse(run.isRunning)
            assertEquals(listOf(listOf(1L, 2L, 3L)), store.saved.keys.toList())
            val laid = store.saved.values.single()
            assertEquals(listOf(1.0, 2.0, 3.0), laid.map { it.withoutStyle()[Setting.TINT] })
            assertTrue(laid.all { it[Setting.CONTRAST] > 0 && it.style?.isExact == false })
            assertEquals(listOf(Edited.STYLED to 3), told.map { it.what to it.count })
            told.single().undo?.invoke()
            assertEquals(emptyMap<Any, Any>(), store.saved)
        }

    @Test
    fun `an exact look takes no thumbnail`() =
        runTest {
            store.problems += 1L to Unfit.OFFLINE
            asked(1).lay(exact, this)
            assertEquals(emptyList<Any>(), store.asked)
            assertEquals(
                20.0,
                store.saved.values
                    .single()
                    .single()[Setting.CONTRAST],
                1e-9,
            )
        }

    @Test
    fun `nothing is asked for what gets no look`() =
        runTest {
            val run = run()
            for (later in 0..1) {
                store.stylable = { Stylable(emptyList(), videos = 2, later) }
                run.ask(longArrayOf(1, 2))
                runCurrent()
                assertNull(run.question)
            }
            assertEquals(listOf(Edited.NO_PHOTOS, Edited.LATER), told.map { it.what })
            run.lay(warm, this)
            assertFalse(run.isRunning)
        }

    @Test
    fun `hundreds of photos are looked at two at a time`() =
        runTest {
            store.looking = CompletableDeferred()
            val run = asked(*LongArray(500) { it + 1L })
            run.lay(warm, this)
            assertTrue(run.isRunning)
            assertEquals(0, run.done)
            run.start(exact)
            store.looking.complete(Unit)
            runCurrent()
            assertEquals(2, store.most)
            assertEquals(500, run.done)
            assertEquals("a second tap is not another run", listOf(500), store.saved.keys.map { it.size })
            assertEquals("in their order", (1L..500L).toList(), store.saved.keys.single())
        }

    @Test
    fun `stopped while it fits, it leaves nothing behind`() =
        runTest {
            store.looking = CompletableDeferred()
            val run = asked(1, 2, 3)
            run.lay(warm, this)
            run.close()
            assertFalse(run.isRunning)
            store.looking.complete(Unit)
            runCurrent()
            assertEquals(emptyMap<Any, Any>(), store.saved)
            assertEquals(emptyList<Any>(), told)
            run.ask(longArrayOf(4))
            runCurrent()
            run.lay(warm, this)
            assertEquals(listOf(listOf(4L)), store.saved.keys.toList())
        }

    @Test
    fun `stopped while it is saved, it can be undone all the same`() =
        runTest {
            store.saving = CompletableDeferred()
            val run = asked(1, 2)
            run.lay(warm, this)
            run.close()
            run.ask(longArrayOf(3))
            runCurrent()
            store.saving.complete(Unit)
            runCurrent()
            assertEquals(listOf(Edited.STYLED to 2), told.map { it.what to it.count })
            told.single().undo?.invoke()
            assertEquals(emptyMap<Any, Any>(), store.saved)
            assertEquals("the next question stays", listOf(3L), run.question?.keys)
            assertFalse(run.hasSaved)
        }

    @Test
    fun `offline only the first photos wait for the server`() =
        runTest {
            (1L..20L).forEach { store.problems += it to Unfit.OFFLINE }
            store.problems -= 9
            val run = asked(*LongArray(20) { it + 1L })
            run.lay(warm, this)
            assertTrue("${store.asked}", store.asked.count { it.second } <= 2)
            assertEquals("what is kept here is enough", listOf(listOf(9L)), store.saved.keys.toList())
            assertEquals(19 to Unfit.OFFLINE, run.missed?.let { it.keys.size to it.problem })
            assertTrue(run.hasSaved)
            assertEquals("told once the page is closed", emptyList<Any>(), told)
            assertNotNull(run.question)
        }

    @Test
    fun `what was missed is tried again with the same look, and all of it undone together`() =
        runTest {
            store.problems += mapOf(2L to Unfit.FAILED, 3L to Unfit.NOT_READY)
            val run = asked(1, 2, 3)
            run.lay(warm, this)
            assertEquals(listOf(2L, 3L) to Unfit.NOT_READY, run.missed?.let { it.keys to it.problem })
            assertEquals(2, run.count)
            store.problems.clear()
            run.retry()
            runCurrent()
            assertEquals(listOf(listOf(1L), listOf(2L, 3L)), store.saved.keys.toList())
            assertNull(run.question)
            assertNull(run.missed)
            assertEquals(listOf(Edited.STYLED to 3), told.map { it.what to it.count })
            told.single().undo?.invoke()
            assertEquals("the last first", listOf(listOf(2L, 3L), listOf(1L)), store.undone)
        }

    @Test
    fun `leaving what was missed tells what was done`() =
        runTest {
            store.problems += 2L to Unfit.FAILED
            val run = asked(1, 2)
            run.lay(warm, this)
            run.close()
            assertEquals(listOf(Edited.STYLED to 1), told.map { it.what to it.count })
            assertNull(run.question)
        }

    @Test
    fun `an imported look without its table is asked for once`() =
        runTest {
            val run = asked(1, 2, 3)
            run.lay(swap, this)
            assertEquals(listOf(true), store.tables)
            assertEquals(3 to Unfit.OFFLINE, run.missed?.let { it.keys.size to it.problem })
            assertEquals(emptyList<Any>(), store.asked)
            assertFalse(run.hasSaved)
        }

    @Test
    fun `a photo edited meanwhile is fitted again, one that is gone is left out`() =
        runTest {
            store.overtaken = listOf(2)
            store.gone += 3
            asked(1, 2, 3).lay(warm, this)
            assertEquals(listOf(1L, 2L, 2L), store.asked.map { it.first })
            assertEquals(listOf(setOf(1L, 2L)), store.saved.keys.map { it.toSet() })
            assertEquals(listOf(Edited.STYLED to 2), told.map { it.what to it.count })
        }

    @Test
    fun `it says when nothing changed, and not when nothing could be saved`() =
        runTest {
            store.gone += 1
            asked(1).lay(warm, this)
            assertEquals(listOf(Edited.UNCHANGED), told.map { it.what })
            store.canSave = false
            val run = asked(2)
            run.lay(warm, this)
            assertNull("the reason shows below the page", run.question)
            assertEquals(1, told.size)
        }
}
