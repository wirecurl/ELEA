package elea.android.ui.photos.edit

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import elea.core.ApiException
import elea.core.Mask
import elea.core.Subject
import elea.core.SubjectKind
import elea.engine.Improvement
import elea.engine.Start
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.completeWith
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

private val SKY = Subject("0b".repeat(32), SubjectKind.SKY)
private val OTHER_SKY = Subject("0c".repeat(32), SubjectKind.SKY)
private val STARTS = listOf(Start(Improvement.BLUER, 60))

@OptIn(ExperimentalCoroutinesApi::class)
class SkySearchTest {
    private var answer = CompletableDeferred<String?>()
    private var reads: (Subject) -> List<Start>? = { STARTS }
    private var asked = 0
    private val read = mutableListOf<Subject>()
    private var gone = 0
    private var masks by mutableStateOf(emptyList<Mask>())
    private var isOn by mutableStateOf(true)
    private val broken = ApiException.Unreachable(IOException("cut off"))

    private fun TestScope.search(): SkySearch {
        val work = CoroutineScope(StandardTestDispatcher(testScheduler) + SupervisorJob())
        val finder =
            PhotoFinder(
                find = {
                    asked += 1
                    answer.await()
                },
                findPersons = { error("nobody asked for them") },
                place = { error("nobody asked where they are") },
                work,
            )
        return SkySearch(
            finder,
            { masks },
            { isOn },
            read = {
                read += it
                reads(it)
            },
            onGone = { gone += 1 },
        )
    }

    /** As long as the app is seen. */
    private fun TestScope.follow(search: SkySearch): Job = backgroundScope.launch { search.follow() }.also { settle() }

    private fun TestScope.settle() =
        repeat(3) {
            Snapshot.sendApplyNotifications()
            runCurrent()
        }

    private fun TestScope.answer(with: Result<String?>) {
        val last = answer
        answer = CompletableDeferred()
        assertTrue(last.completeWith(with))
        settle()
    }

    @Test
    fun `it is looked for without being asked, and what suits it is read`() =
        runTest {
            val search = search()
            assertEquals(Sought.Searching, search.sought)
            follow(search)
            assertEquals(Sought.Searching to 1, search.sought to asked)
            answer(Result.success(SKY.map))
            assertEquals(Sought.Found(SKY, STARTS), search.sought)
        }

    @Test
    fun `a photo without one, or with next to nothing of it, says so`() =
        runTest {
            val search = search()
            follow(search)
            answer(Result.success(null))
            assertEquals(Sought.None to 0, search.sought to read.size)

            reads = { null }
            masks = listOf(Mask(subject = SKY))
            settle()
            assertEquals(Sought.None to 1, search.sought to read.size)
        }

    @Test
    fun `a mask tells where it is, and nobody has to look for it after that`() =
        runTest {
            masks = listOf(Mask(subject = SKY))
            isOn = false
            val search = search()
            follow(search)
            assertEquals(Sought.Found(SKY, STARTS), search.sought)
            masks = emptyList()
            settle()
            assertEquals(Sought.Found(SKY, STARTS), search.sought)
            assertEquals("read once", 1, read.size)
            masks = listOf(Mask(subject = OTHER_SKY))
            settle()
            assertEquals(Sought.Found(OTHER_SKY, STARTS) to 0, search.sought to asked)
        }

    @Test
    fun `a server that finds none is not asked`() =
        runTest {
            isOn = false
            val search = search()
            follow(search)
            assertNull(search.sought)
            isOn = true
            settle()
            assertEquals(Sought.Searching to 1, search.sought to asked)
        }

    @Test
    fun `masks of as much else as there may be leave no room for it`() =
        runTest {
            val (one, two) = listOf("0e", "0f").map { Mask(subject = Subject(it.repeat(32), SubjectKind.PERSON)) }
            masks = listOf(one, two)
            val search = search()
            follow(search)
            assertEquals(Sought.Full to 0, search.sought to asked)
            masks = listOf(one)
            settle()
            assertEquals(Sought.Searching to 1, search.sought to asked)
        }

    @Test
    fun `what failed is tried again when the user asks, and only then`() =
        runTest {
            val search = search()
            follow(search)
            search.retry()
            settle()
            assertEquals("it is at it", 1, asked)
            answer(Result.failure(broken))
            assertEquals(Sought.Failed(SubjectProblem.OFFLINE) to 1, search.sought to asked)
            search.retry()
            settle()
            assertEquals(Sought.Searching to 2, search.sought to asked)
            answer(Result.success(SKY.map))
            search.retry()
            settle()
            assertEquals(Sought.Found(SKY, STARTS) to 2, search.sought to asked)
        }

    @Test
    fun `where it is can be known, and what suits it not be read`() =
        runTest {
            reads = { throw broken }
            val search = search()
            follow(search)
            answer(Result.success(SKY.map))
            assertEquals(Sought.Failed(SubjectProblem.OFFLINE), search.sought)
            reads = { STARTS }
            search.retry()
            settle()
            assertEquals(Sought.Found(SKY, STARTS) to 1, search.sought to asked)
        }

    @Test
    fun `behind another app nothing goes on, and each return asks once`() =
        runTest {
            val search = search()
            val first = follow(search)
            first.cancel()
            settle()
            answer(Result.failure(broken))
            assertEquals("nobody heard it", Sought.Searching, search.sought)
            val second = follow(search)
            assertEquals(2, asked)
            answer(Result.failure(broken))
            assertEquals(Sought.Failed(SubjectProblem.OFFLINE) to 2, search.sought to asked)
            second.cancel()
            follow(search)
            answer(Result.success(SKY.map))
            assertEquals(Sought.Found(SKY, STARTS) to 3, search.sought to asked)
        }

    @Test
    fun `a return to what is known asks and reads nothing`() =
        runTest {
            val search = search()
            val first = follow(search)
            answer(Result.success(SKY.map))
            first.cancel()
            follow(search)
            assertEquals(Triple(Sought.Found(SKY, STARTS), 1, 1), Triple(search.sought, asked, read.size))
        }

    @Test
    fun `only a server that does not find what it was said to is asked what it does`() =
        runTest {
            val search = search()
            follow(search)
            for ((code, count) in listOf("too_many_subjects" to 0, "model_not_ready" to 1, "subjects_disabled" to 2)) {
                answer(Result.failure(ApiException.Refused(409, code, emptyList(), null, "")))
                assertEquals(code, count, gone)
                search.retry()
                settle()
            }
        }
}
