package elea.android.ui.people

import elea.core.ApiException
import elea.store.FaceChange
import elea.store.Faces
import elea.store.Person
import elea.store.PersonChange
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
class PeopleEditsTest {
    private val offline = ApiException.Unreachable(IOException())
    private val anna = Person("anna", "Anna", isHidden = false, isShared = false)

    private class Store : PeopleStore {
        val done = mutableListOf<String>()
        var changes = true
        var answer = CompletableDeferred<Unit>()

        private fun did(what: String): Undo {
            done += what
            return { done += "undo $what" }
        }

        override suspend fun change(change: PersonChange) = if (changes) did("change ${change.person}") else null

        override suspend fun change(change: FaceChange) = if (changes) did("frame") else null

        override suspend fun merge(
            kept: String,
            other: String,
        ): Undo {
            answer.await()
            return did("merge $other into $kept")
        }

        override suspend fun keepApart(
            person: String,
            other: String,
        ): Undo {
            answer.await()
            return did("keep $person and $other apart")
        }
    }

    private val store = Store()
    private val outcomes = mutableListOf<PeopleOutcome>()

    private fun TestScope.edits() =
        PeopleEdits(store, backgroundScope).also { edits ->
            backgroundScope.launch { edits.outcomes.collect { outcomes += it } }
        }

    private fun texts() = outcomes.map { if (it is PeopleOutcome.Done) it.text else "failed" }

    private fun hide() = PersonChange.Hide("anna", hidden = true)

    @Test
    fun `a change closes its question at once and can be undone`() =
        runTest {
            val edits = edits()
            edits.ask(PersonQuestion.Name(anna, face = null))
            edits.change(hide(), "hidden")
            assertNull(edits.question)
            runCurrent()
            assertEquals(listOf("hidden"), texts())
            assertEquals(1, edits.said)

            edits.undo(outcomes.single() as PeopleOutcome.Done)
            runCurrent()
            assertEquals(listOf("change anna", "undo change anna"), store.done)
            assertEquals(2, edits.said)
        }

    @Test
    fun `says nothing about what changed nothing`() =
        runTest {
            store.changes = false
            val edits = edits()
            edits.change(hide(), "hidden")
            runCurrent()
            assertEquals(emptyList<String>(), texts())
            assertEquals(0, edits.said)
        }

    @Test
    fun `whom a face was said not to show is not asked about again until that is undone`() =
        runTest {
            val edits = edits()
            edits.reject("face", Faces.Of(longArrayOf(7)), "anna", "not Anna")
            assertEquals(setOf("face" to "anna"), edits.denied)
            runCurrent()
            assertEquals(listOf("not Anna"), texts())

            edits.undo(outcomes.single() as PeopleOutcome.Done)
            runCurrent()
            assertEquals(emptySet<Pair<String, String>>(), edits.denied)
        }

    @Test
    fun `the editor of a frame closes once it changed something, not when that was impossible`() =
        runTest {
            val edits = edits()
            val done = { store.done += "closed" }
            store.changes = false
            edits.change(FaceChange.Dismiss(7), "removed") { done() }
            runCurrent()
            assertEquals(emptyList<String>(), store.done)

            store.changes = true
            edits.change(FaceChange.Dismiss(7), "removed") { done() }
            runCurrent()
            assertEquals(listOf("frame", "closed"), store.done)
        }

    @Test
    fun `a question for the server stays until it did, and nothing else is done meanwhile`() =
        runTest {
            val edits = edits()
            edits.ask(PersonQuestion.Merge(anna, face = null))
            edits.merge("ben", "anna", "merged")
            runCurrent()
            assertTrue(edits.busy)

            edits.dismiss()
            edits.change(hide(), "hidden")
            edits.merge("cleo", "anna", "merged twice")
            runCurrent()
            assertTrue(edits.question is PersonQuestion.Merge)
            assertEquals("anna", edits.now("anna"))

            store.answer.complete(Unit)
            runCurrent()
            assertFalse(edits.busy)
            assertNull(edits.question)
            assertEquals(listOf("merge anna into ben"), store.done)
            assertEquals(listOf("merged"), texts())
        }

    @Test
    fun `an open question says why the server did not do it, until it is asked anew`() =
        runTest {
            store.answer.completeExceptionally(offline)
            val edits = edits()
            val question = PersonQuestion.Merge(anna, face = null)
            edits.ask(question)
            edits.merge("ben", "anna", "merged")
            runCurrent()
            assertFalse(edits.busy)
            assertSame(offline, edits.failure)
            assertSame(question, edits.question)
            assertEquals(emptyList<String>(), texts())
            assertEquals("anna", edits.now("anna"))

            edits.ask(question)
            assertNull(edits.failure)
        }

    @Test
    fun `without a question a failure is told`() =
        runTest {
            store.answer.completeExceptionally(offline)
            val edits = edits()
            edits.keepApart("anna", "ben", "apart")
            runCurrent()
            assertEquals(listOf("failed"), texts())
            assertNull(edits.failure)
        }

    @Test
    fun `follows who became whom, and back`() =
        runTest {
            store.answer.complete(Unit)
            val edits = edits()
            edits.merge("ben", "anna", "first")
            runCurrent()
            edits.merge("cleo", "ben", "second")
            runCurrent()
            assertEquals("cleo", edits.now("anna"))

            edits.undo(outcomes.last() as PeopleOutcome.Done)
            assertEquals("ben", edits.now("anna"))
        }

    @Test
    fun `somebody who is themselves again can become another one's`() =
        runTest {
            store.answer.complete(Unit)
            val edits = edits()
            edits.merge("ben", "anna", "here")
            runCurrent()
            // Undone elsewhere meanwhile.
            edits.merge("anna", "ben", "back")
            runCurrent()
            assertEquals("anna", edits.now("ben"))
            assertEquals("anna", edits.now("anna"))
        }
}
