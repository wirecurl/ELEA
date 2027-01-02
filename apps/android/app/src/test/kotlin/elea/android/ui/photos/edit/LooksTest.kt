package elea.android.ui.photos.edit

import androidx.compose.runtime.snapshots.Snapshot
import elea.core.PhotoSize
import elea.engine.Base
import elea.engine.Colour
import elea.engine.Offer
import elea.engine.PhotoDraft
import elea.engine.Pixels
import elea.engine.Setting
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

private const val SHA = "abababababababababababababababababababababababababababababababab"

@OptIn(ExperimentalCoroutinesApi::class)
class LooksTest {
    private fun preset(
        id: Int,
        name: String,
        adjustments: String,
        group: String? = null,
    ) = """{"id":"$id","name":"$name","group":${group?.let { "\"$it\"" }},"notes":[],"adjustments":$adjustments}"""

    private val warm = preset(1, "Warm", """{"temperature":30.0}""", "Mine")
    private val lamp = preset(3, "Lamp", """{"temperature":90.0}""")
    private val swap = preset(2, "Swap", """{"look":{"name":"Swap","lut":"$SHA","strength":100.0}}""")

    private class Store : LookStore {
        override val presets = MutableStateFlow("[]")
        var refreshed = 0
        var tables = CompletableDeferred<ByteArray?>(value = null)
        var thumbnails = CompletableDeferred<Pixels?>(value = null)

        override suspend fun refresh() {
            refreshed += 1
        }

        override suspend fun table(sha256: String) = tables.await()

        override suspend fun thumbnail() = thumbnails.await()
    }

    private val store = Store()
    private val state = EditorState(Step(PhotoDraft(PhotoSize(400, 300))))
    private val photo = Pixels(40, 30, ByteArray(40 * 30 * 4) { if (it % 4 == 3) -1 else 90 })

    private fun TestScope.looks(): Looks {
        val looks = Looks(state, store, 8, StandardTestDispatcher(testScheduler)) { photo }
        backgroundScope.launch { looks.follow() }
        settle()
        return looks
    }

    /** What reads state hears of a change once that is told. */
    private fun TestScope.settle() {
        repeat(2) {
            Snapshot.sendApplyNotifications()
            runCurrent()
        }
    }

    private fun TestScope.lay(
        looks: Looks,
        offer: Offer?,
        strength: Double = 100.0,
    ) {
        backgroundScope.launch { looks.lay(offer, strength) }
        settle()
    }

    private operator fun Looks.get(id: String) = offers.single { it.id == id }

    @Test
    fun `a look is laid on what the user set, stays itself in other strengths and comes off again`() =
        runTest {
            store.presets.value = "[$warm]"
            state.change(state.colour.with(Setting.TINT, 7.0))
            val own = state.colour
            val looks = looks()
            assertEquals(1, store.refreshed)
            assertNotNull(looks.plain)
            assertNull(looks.chosen)

            lay(looks, looks["look:golden"])
            assertEquals("look:golden", looks.chosen?.id)
            lay(looks, looks["1"])
            assertEquals("Warm" to 100.0, state.colour.style?.let { it.name to it.strength })
            assertEquals(own.own, state.colour.own)
            state.change(state.colour.withStrength(40.0))
            settle()
            assertEquals("1", looks.chosen?.id)
            assertEquals("the photo without it is the same", 1, looks.round)
            lay(looks, null)
            assertEquals(own, state.colour)
            repeat(4) { state.undo() }
            assertEquals("each was a step", own, state.colour)
        }

    @Test
    fun `a look has the temperature of the picture, also where the photo starts from the light behind it`() =
        runTest {
            store.presets.value = "[$lamp]"
            state.hasLight = true
            val looks = looks()
            lay(looks, looks["3"])
            assertEquals(Base.LIGHT, state.colour.base)
            val lit = state.colour[Setting.TEMPERATURE]
            assertEquals("3", looks.chosen?.id)
            lay(looks, null)
            assertEquals(Colour.PLAIN, state.colour)

            state.hasLight = false
            settle()
            lay(looks, looks["3"])
            assertEquals(Base.PICTURE, state.colour.base)
            val plain = state.colour[Setting.TEMPERATURE]
            assertTrue("$lit $plain", lit > 25 && lit < plain - 5)
        }

    @Test
    fun `it is fitted once, and anew when the photo below it changes`() =
        runTest {
            val looks = looks()
            val golden = looks["look:golden"]

            suspend fun fitted(): Fitted? {
                looks.fit(golden)
                return looks.fittedOf(golden)
            }
            val before = fitted()
            assertSame(before, fitted())
            state.change(state.colour.with(Setting.EXPOSURE, 2.0))
            settle()
            assertSame("until there is another, it stays on show", before, looks.fittedOf(golden))
            val after = fitted()
            assertNotSame(before, after)
            assertFalse(checkNotNull(before?.tile).bytes.contentEquals(checkNotNull(after?.tile).bytes))
        }

    @Test
    fun `what was chosen first gives way to what is chosen after it, and waits for the photo`() =
        runTest {
            store.thumbnails = CompletableDeferred()
            val looks = looks()
            assertTrue("their names are there", looks.offers.size > 10)
            lay(looks, looks["look:golden"])
            lay(looks, looks["look:dusk"])
            assertEquals("look:dusk", looks.awaited)
            assertEquals(Colour.PLAIN, state.colour)
            store.thumbnails.complete(photo)
            settle()
            assertNull(looks.awaited)
            assertEquals("look:dusk", looks.chosen?.id)
            state.undo()
            assertEquals(Colour.PLAIN, state.colour)
        }

    @Test
    fun `without its table a look is not to be had`() =
        runTest {
            store.presets.value = "[$swap]"
            val looks = looks()
            lay(looks, looks["2"])
            assertEquals(Colour.PLAIN, state.colour)
            assertNull(looks.awaited)
            assertNull(checkNotNull(looks.fittedOf(looks["2"])).style)
        }

    @Test
    fun `a preset that is changed is another one`() =
        runTest {
            store.presets.value = "[$warm]"
            val looks = looks()
            lay(looks, looks["1"])
            store.presets.value = "[${warm.replace("30.0", "50.0")}]"
            settle()
            assertNull(looks.chosen)
            lay(looks, looks["1"], strength = 50.0)
            assertTrue("half of about 50", state.colour[Setting.TEMPERATURE] in 20.0..25.0)
        }

    @Test
    fun `nothing is worked out any more once it is closed`() =
        runTest {
            val looks = looks()
            val golden = looks["look:golden"]
            looks.close()
            settle()
            assertNull(looks.fit(golden))
            store.presets.value = "[$warm]"
            settle()
            assertFalse(looks.offers.any { it.name == "Warm" })
        }

    @Test
    fun `presets are listed by group and name`() {
        fun offer(
            name: String,
            group: String? = null,
        ) = Offer(id = name, name = name, group = group)
        val looks = listOf(Offer("look:soft", "soft"), Offer("look:clear", "clear"))
        val presets = listOf(offer("b", "Z"), offer("d"), offer("a", "Z"), offer("c", "Y"))
        val shelves = (listOf(Offer("auto")) + looks + presets).shelves(compareBy { it.toString() })
        assertEquals(listOf(null, "Y", "Z", null), shelves.map { it.group })
        assertEquals(
            listOf(looks.map { it.id }, listOf("c"), listOf("a", "b"), listOf("d")),
            shelves.map { shelf -> shelf.offers.map { it.id } },
        )
        assertEquals(1, looks.shelves(compareBy { it.toString() }).size)
        assertEquals(shelves.size, shelves.map { it.key }.toSet().size)
    }
}
