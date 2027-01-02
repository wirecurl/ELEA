package elea.android.ui.photos.edit

import elea.core.ApiException
import elea.core.PhotoPerson
import elea.core.PhotoPersons
import elea.core.SubjectKind
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.async
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

@OptIn(ExperimentalCoroutinesApi::class)
class PhotoFinderTest {
    private var answer = CompletableDeferred<String?>()
    private var persons = CompletableDeferred<PhotoPersons>()
    private val placed = mutableListOf<List<PhotoPerson>>()
    private val sought = mutableListOf<SubjectKind>()
    private var givenUp = 0

    private fun TestScope.finder() =
        PhotoFinder(
            find = {
                sought += it
                orGivenUp(answer)
            },
            findPersons = {
                sought += SubjectKind.PERSON
                orGivenUp(persons)
            },
            place = {
                placed += it
                emptyList()
            },
            work = CoroutineScope(StandardTestDispatcher(testScheduler) + SupervisorJob()),
        )

    private suspend fun <T> orGivenUp(answer: Deferred<T>): T =
        try {
            answer.await()
        } catch (e: CancellationException) {
            givenUp += 1
            throw e
        }

    /** One who asks, apart from the others. */
    private fun <T> TestScope.asking(ask: suspend () -> T): Deferred<T> =
        CoroutineScope(StandardTestDispatcher(testScheduler) + SupervisorJob()).async { ask() }.also { runCurrent() }

    @Test
    fun `two who want the same ask once, and what is found stays`() =
        runTest {
            val finder = finder()
            val both = List(2) { asking { finder.find(SubjectKind.SKY) } }
            answer.complete("sky")
            runCurrent()
            assertEquals(listOf("sky", "sky"), both.map { it.await() })
            assertEquals("sky", finder.find(SubjectKind.SKY))
            assertEquals(listOf(SubjectKind.SKY), sought)
        }

    @Test
    fun `that there is none stays as well`() =
        runTest {
            val finder = finder()
            answer.complete(null)
            persons.complete(PhotoPersons(emptyList()))
            repeat(2) {
                assertEquals(null, finder.find(SubjectKind.SUBJECT))
                assertEquals(PhotoPersons(emptyList()), finder.findPersons())
            }
            assertEquals(listOf(SubjectKind.SUBJECT, SubjectKind.PERSON), sought)
        }

    @Test
    fun `where persons are is told once, and only to who wants it`() =
        runTest {
            val finder = finder()
            val person = PhotoPerson("0a", 0.0, 0.0, 1.0, 1.0)
            persons.complete(PhotoPersons(listOf(person)))
            finder.findPersons()
            assertEquals(emptyList<List<PhotoPerson>>(), placed)
            repeat(2) { finder.placePersons() }
            assertEquals(listOf(listOf(person)) to listOf(SubjectKind.PERSON), placed to sought)
        }

    @Test
    fun `each kind is a question of its own`() =
        runTest {
            val finder = finder()
            asking { finder.find(SubjectKind.SKY) }
            asking { finder.find(SubjectKind.SUBJECT) }
            asking { finder.findPersons() }
            assertEquals(listOf(SubjectKind.SKY, SubjectKind.SUBJECT, SubjectKind.PERSON), sought)
        }

    @Test
    fun `who gives up does so for nobody else`() =
        runTest {
            val finder = finder()
            val (first, second) = List(2) { asking { finder.find(SubjectKind.SKY) } }
            first.cancel()
            runCurrent()
            assertEquals(0, givenUp)
            answer.complete("sky")
            runCurrent()
            assertEquals("sky", second.await())
        }

    @Test
    fun `nobody waits any more, so it ends, and the next one asks anew`() =
        runTest {
            val finder = finder()
            List(2) { asking { finder.find(SubjectKind.SKY) } }.forEach { it.cancel() }
            runCurrent()
            assertEquals(1, givenUp)
            val next = asking { finder.find(SubjectKind.SKY) }
            answer.complete("sky")
            runCurrent()
            assertEquals("sky" to 2, next.await() to sought.size)
        }

    @Test
    fun `a failure is that of all who wait, and does not stay`() =
        runTest {
            val finder = finder()
            val both = List(2) { asking { finder.find(SubjectKind.SKY) } }
            val last = answer
            answer = CompletableDeferred("sky")
            last.completeExceptionally(ApiException.Unreachable(IOException("cut off")))
            runCurrent()
            assertTrue(both.all { it.getCompletionExceptionOrNull() is ApiException.Unreachable })
            assertEquals("sky", finder.find(SubjectKind.SKY))
            assertEquals(2, sought.size)
        }

    @Test
    fun `it ends with the editor`() =
        runTest {
            val finder = finder()
            val one = asking { finder.findPersons() }
            finder.onRetired()
            runCurrent()
            assertEquals(1, givenUp)
            assertFalse(one.isActive)
        }
}
