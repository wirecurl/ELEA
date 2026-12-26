package elea.android.ui.corrections

import elea.core.ApiException
import elea.store.Coordinates
import elea.store.Correction
import elea.store.PhotoContent
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

@OptIn(ExperimentalCoroutinesApi::class)
class CorrectionEditsTest {
    private val offline = ApiException.Unreachable(IOException())
    private val keys = longArrayOf(1, 2, 3)
    private val shift = Correction.ShiftTime(60)

    private class Store : CorrectionStore {
        val done = mutableListOf<String>()
        var changes = true
        var answer = CompletableDeferred<Pair<Int, ApiException?>>()

        private fun made(
            what: String,
            count: Int,
        ): CorrectionMade {
            done += what
            return CorrectionMade(count) { done += "undo $what" }
        }

        override suspend fun correct(
            correction: Correction,
            keys: LongArray,
        ) = if (changes) made("$correction", keys.size) else null

        override suspend fun deny(
            content: PhotoContent,
            keys: LongArray,
        ) = if (changes) made("no $content", keys.size) else null

        override suspend fun recognise(
            key: Long,
            shows: Set<PhotoContent>,
        ) = if (changes) made("$key shows $shows", 1) else null

        override suspend fun reset(
            ofLocation: Boolean,
            keys: LongArray,
        ): Pair<CorrectionMade?, ApiException?> {
            val (count, failure) = answer.await()
            return (if (count > 0) made("reset ${if (ofLocation) "location" else "time"}", count) else null) to failure
        }
    }

    private val store = Store()
    private val outcomes = mutableListOf<CorrectionOutcome>()

    private fun TestScope.edits() =
        CorrectionEdits(store, backgroundScope).also { edits ->
            backgroundScope.launch { edits.outcomes.collect { outcomes += it } }
        }

    private fun done() = outcomes.filterIsInstance<CorrectionOutcome.Done>()

    @Test
    fun `a correction closes its question at once and can be undone`() =
        runTest {
            val edits = edits()
            edits.ask(CorrectionQuestion.Time(keys))
            edits.correct(shift, keys)
            assertNull(edits.question)
            runCurrent()
            assertEquals(listOf(Corrected.TIME to 3), done().map { it.what to it.change.count })
            assertEquals(1, edits.said)

            edits.undo(done().single().change)
            runCurrent()
            assertEquals(listOf("$shift", "undo $shift"), store.done)
            assertEquals("others ask again after that, too", 2, edits.said)
        }

    @Test
    fun `says what was corrected`() =
        runTest {
            val edits = edits()
            edits.correct(Correction.SetLocation(Coordinates(1.0, 2.0)), keys)
            edits.correct(Correction.RemoveLocation, keys)
            runCurrent()
            assertEquals(listOf(Corrected.LOCATION, Corrected.LOCATION_REMOVED), done().map { it.what })
        }

    @Test
    fun `what changes nothing says nothing`() =
        runTest {
            val edits = edits()
            store.changes = false
            edits.correct(shift, keys)
            runCurrent()
            assertEquals(emptyList<CorrectionOutcome>(), outcomes)
            assertEquals(0, edits.said)
        }

    @Test
    fun `what photos show can be denied and taken back`() =
        runTest {
            val edits = edits()
            edits.deny(PhotoContent.RECEIPT, keys)
            runCurrent()
            val denied = outcomes.single() as CorrectionOutcome.Denied
            assertEquals(PhotoContent.RECEIPT to 3, denied.content to denied.change.count)
            edits.undo(denied.change)
            store.changes = false
            edits.deny(PhotoContent.RECEIPT, keys)
            runCurrent()
            assertEquals(listOf("no RECEIPT", "undo no RECEIPT"), store.done)
            assertEquals("when none does, there is nothing to tell", 1, outcomes.size)
        }

    @Test
    fun `what a photo is recognised as is asked with what it is now`() =
        runTest {
            val edits = edits()
            val question = CorrectionQuestion.Contents(7)
            assertNull(question.before)
            question.begin(setOf(PhotoContent.RECEIPT))
            edits.ask(question)
            assertEquals(question.before, question.shown)
            question.shown += PhotoContent.HANDWRITING
            edits.recognise(question.key, question.shown)
            assertNull(edits.question)
            runCurrent()
            assertEquals(listOf("7 shows [RECEIPT, HANDWRITING]"), store.done)
            assertEquals(listOf(Corrected.CONTENTS to 1), done().map { it.what to it.change.count })
        }

    @Test
    fun `the question stays until the server went back to the files`() =
        runTest {
            val edits = edits()
            val question = CorrectionQuestion.Location(keys)
            edits.ask(question)
            edits.resetLocation(keys)
            runCurrent()
            assertTrue(edits.busy)
            // Nothing else can be done meanwhile.
            edits.dismiss()
            edits.resetTime(keys)
            edits.correct(shift, keys)
            assertSame(question, edits.question)

            store.answer.complete(2 to null)
            runCurrent()
            assertFalse(edits.busy)
            assertNull(edits.question)
            assertEquals(listOf("reset location"), store.done)
            assertEquals(listOf(Corrected.LOCATION_RESET to 2), done().map { it.what to it.change.count })
            assertFalse(done().single().isPartial)
        }

    @Test
    fun `without the server the question says why, and it can be tried again`() =
        runTest {
            val edits = edits()
            edits.ask(CorrectionQuestion.Time(keys))
            store.answer.complete(0 to offline)
            edits.resetTime(keys)
            runCurrent()
            assertSame(offline, edits.failure)
            assertFalse(edits.busy)
            assertEquals(emptyList<CorrectionOutcome>(), outcomes)

            store.answer = CompletableDeferred(3 to null)
            edits.resetTime(keys)
            runCurrent()
            assertNull(edits.failure)
            assertNull(edits.question)
            assertEquals(listOf(Corrected.TIME_RESET), done().map { it.what })
        }

    @Test
    fun `without a question a failure is told`() =
        runTest {
            val edits = edits()
            store.answer.complete(0 to offline)
            edits.resetTime(keys)
            runCurrent()
            assertSame(offline, (outcomes.single() as CorrectionOutcome.Failed).failure)
            assertNull(edits.failure)
        }

    @Test
    fun `what the server did before it failed is told and can be undone`() =
        runTest {
            val edits = edits()
            edits.ask(CorrectionQuestion.Time(keys))
            store.answer.complete(1 to offline)
            edits.resetTime(keys)
            runCurrent()
            assertTrue(done().single().isPartial)
            assertNull(edits.question)
            edits.undo(done().single().change)
            runCurrent()
            assertEquals(listOf("reset time", "undo reset time"), store.done)
        }

    @Test
    fun `files that say the same leave nothing to tell`() =
        runTest {
            val edits = edits()
            edits.ask(CorrectionQuestion.Time(keys))
            store.answer.complete(0 to null)
            edits.resetTime(keys)
            runCurrent()
            assertNull(edits.question)
            assertEquals(emptyList<CorrectionOutcome>(), outcomes)
        }

    @Test
    fun `dismissing a question forgets its failure`() =
        runTest {
            val edits = edits()
            edits.ask(CorrectionQuestion.Time(keys))
            store.answer.complete(0 to offline)
            edits.resetTime(keys)
            runCurrent()
            edits.dismiss()
            edits.ask(CorrectionQuestion.Time(keys))
            assertNull(edits.failure)
        }
}
