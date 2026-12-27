package elea.android.ui.photos

import elea.store.LabelChange
import elea.store.LabelShares
import elea.store.LabelsRestored
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private val shares = LabelShares(3, listOf(5 to 1, null to 2), listOf("Strand" to 3, "Zoo" to 1))

class LabelDraftTest {
    private val draft = LabelDraft(shares)

    @Test
    fun `what is not touched stays`() {
        assertNull("they differ", draft.shown)
        assertFalse(draft.change.isSet)
        assertEquals(LabelChange(stars = 0), draft.copy(stars = 0).change)
    }

    @Test
    fun `stars that all have already are no change`() {
        val four = LabelDraft(LabelShares(2, listOf(4 to 2), emptyList()))
        assertEquals(4, four.shown)
        assertFalse(four.copy(stars = 4).change.isSet)
        assertEquals(LabelChange(stars = 0), four.copy(stars = 0).change)
        val none = LabelDraft(LabelShares(2, listOf(null to 2), emptyList()))
        assertEquals(0, none.shown)
        assertFalse(none.copy(stars = 0).change.isSet)
    }

    @Test
    fun `a keyword of some goes to all, then to none, and then stays with those`() {
        val all = draft.toggled("Zoo")
        assertEquals(LabelChange(add = listOf("Zoo")), all.change)
        assertEquals(LabelChange(remove = listOf("Zoo")), all.toggled("Zoo").change)
        assertFalse(
            all
                .toggled("Zoo")
                .toggled("Zoo")
                .change.isSet,
        )
    }

    @Test
    fun `a keyword of all goes and comes back`() {
        assertEquals(LabelChange(remove = listOf("Strand")), draft.toggled("Strand").change)
        assertFalse(
            draft
                .toggled("Strand")
                .toggled("Strand")
                .change.isSet,
        )
    }

    @Test
    fun `one that is typed is new only where nobody has it`() {
        assertEquals(LabelChange(add = listOf("Zoo")), draft.with("ZOO").change)
        assertFalse("all have it", draft.with("strand").change.isSet)
        assertFalse(
            draft
                .toggled("Strand")
                .with("strand")
                .change.isSet,
        )
        val added = draft.with("Boot").with("boot")
        assertEquals(LabelChange(add = listOf("Boot")), added.change)
        assertEquals(listOf("Strand", "Zoo", "Boot"), added.names)
        assertEquals(draft, added.toggled("Boot"))
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class LabellingsTest {
    private class Store : LabelStore {
        val known = CompletableDeferred<LabelShares>()
        val done = mutableListOf<Pair<LabelChange, List<Long>>>()
        var changed: LabelsChanged? = LabelsChanged(2) { LabelsRestored(1, 1) }

        override suspend fun shares(keys: LongArray) = known.await()

        override suspend fun change(
            change: LabelChange,
            keys: LongArray,
        ): LabelsChanged? = changed.also { done += change to keys.toList() }
    }

    private val store = Store()

    @Test
    fun `changes what it asked about, tells of it and takes it back`() =
        runTest {
            val labellings = Labellings(store, backgroundScope)
            val told = mutableListOf<LabelsChanged>()
            val restored = mutableListOf<LabelsRestored>()
            backgroundScope.launch { labellings.changed.collect { told += it } }
            backgroundScope.launch { labellings.restored.collect { restored += it } }
            labellings.ask(longArrayOf(1, 2, 3))
            runCurrent()
            labellings.confirm()
            runCurrent()
            assertTrue("nothing is known yet", store.done.isEmpty())

            store.known.complete(shares)
            runCurrent()
            checkNotNull(labellings.question).let { it.draft = checkNotNull(it.draft).copy(stars = 3) }
            labellings.confirm()
            runCurrent()
            assertNull(labellings.question)
            assertEquals(listOf(LabelChange(stars = 3) to listOf(1L, 2L, 3L)), store.done)
            labellings.undo(told.single())
            runCurrent()
            assertEquals(listOf(LabelsRestored(1, 1)), restored)
        }

    @Test
    fun `says nothing when nothing changed`() =
        runTest {
            store.changed = null
            store.known.complete(shares)
            val labellings = Labellings(store, backgroundScope)
            val told = mutableListOf<LabelsChanged>()
            backgroundScope.launch { labellings.changed.collect { told += it } }
            labellings.ask(longArrayOf(1))
            runCurrent()
            labellings.confirm()
            runCurrent()
            assertEquals(1, store.done.size)
            assertTrue(told.isEmpty())
        }
}
