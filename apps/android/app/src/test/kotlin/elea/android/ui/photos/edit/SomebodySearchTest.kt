package elea.android.ui.photos.edit

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import elea.core.ApiException
import elea.core.Mask
import elea.core.PhotoPerson
import elea.core.PhotoPersons
import elea.core.Subject
import elea.core.SubjectKind
import elea.engine.Base
import elea.engine.Improved
import elea.engine.Improvement
import elea.engine.Start
import elea.engine.improvements
import elea.engine.withImprovement
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.io.IOException

private val STARTS = listOf(Start(Improvement.BRIGHTER, 45))
private val EVERYONE = Subject("0e".repeat(32), SubjectKind.EVERYONE)
private val ONE = Subject("0c".repeat(32), SubjectKind.PERSON)
private val TWO = Subject("0d".repeat(32), SubjectKind.PERSON)
private val DOG = Subject("0a".repeat(32))
private val SKY = Subject("0b".repeat(32), SubjectKind.SKY)
private val BOTH = PhotoPersons(listOf(ONE, TWO).map { PhotoPerson(it.map, 0.1, 0.1, 0.2, 0.8) }, EVERYONE.map)
private val NOBODY = PhotoPersons(emptyList())

@OptIn(ExperimentalCoroutinesApi::class)
class SomebodySearchTest {
    private var persons: () -> PhotoPersons = { BOTH }
    private var dog: () -> String? = { DOG.map }
    private var reads: (Subject) -> List<Start>? = { STARTS }
    private val asked = mutableListOf<SubjectKind>()
    private val read = mutableListOf<Subject>()
    private var gone = 0
    private var masks by mutableStateOf(emptyList<Mask>())
    private var level by mutableStateOf(PersonLevel(isFound = true, hasEveryone = true))
    private var isHeld by mutableStateOf(false)
    private val isAsked = mutableStateOf(false)
    private val held = mutableStateOf<Subject?>(null)
    private val broken = ApiException.Unreachable(IOException("cut off"))

    private fun TestScope.search(): SomebodySearch {
        val finder =
            PhotoFinder(
                find = {
                    asked += it
                    dog()
                },
                findPersons = {
                    asked += SubjectKind.PERSON
                    persons()
                },
                place = { error("nobody asked where they are") },
                CoroutineScope(StandardTestDispatcher(testScheduler) + SupervisorJob()),
            )
        return SomebodySearch(
            finder,
            { masks },
            laid = { masks.improvements(Base.PICTURE)[Improved.SUBJECT] },
            { level },
            { isHeld },
            isAsked,
            held,
            read = {
                read += it
                reads(it)
            },
            onGone = { gone += 1 },
        )
    }

    private fun TestScope.follow(search: SomebodySearch): Job =
        backgroundScope.launch { search.follow() }.also { settle() }

    private fun TestScope.settle() =
        repeat(4) {
            Snapshot.sendApplyNotifications()
            runCurrent()
        }

    private fun improved(
        subject: Subject,
        before: List<Mask> = emptyList(),
    ) = before.withImprovement(Improvement.BRIGHTER, 50, subject, Base.PICTURE).masks

    @Test
    fun `they are looked for after the sky, all together come first, and the subject is not looked for`() =
        runTest {
            isHeld = true
            val search = search()
            follow(search)
            assertEquals(Sought.Searching to emptyList<SubjectKind>(), search.sought to asked)
            isHeld = false
            settle()
            assertEquals(Sought.Found(EVERYONE, STARTS), search.sought)
            assertEquals(listOf(EVERYONE, ONE, TWO), search.choices.map { it.subject })
            assertEquals(listOf(SubjectKind.PERSON) to SubjectKind.PERSON, asked to search.kind)
        }

    @Test
    fun `who wants them need not wait for the sky`() =
        runTest {
            isHeld = true
            val search = search()
            follow(search)
            search.ask()
            settle()
            assertEquals(Sought.Found(EVERYONE, STARTS), search.sought)
        }

    @Test
    fun `where they are not drawn together they are improved one at a time`() =
        runTest {
            level = PersonLevel(isFound = true, hasEveryone = false)
            val search = search()
            follow(search)
            assertEquals(listOf(ONE, TWO) to ONE, search.choices.map { it.subject } to search.subject)
        }

    @Test
    fun `one who is chosen or was improved stays so`() =
        runTest {
            val search = search()
            follow(search)
            search.choose(TWO)
            settle()
            assertEquals(Sought.Found(TWO, STARTS), search.sought)
            masks = improved(ONE)
            settle()
            assertEquals(ONE, search.subject)
            masks = emptyList()
            settle()
            assertEquals(ONE, search.subject)
            assertEquals("as the editor keeps it", ONE, held.value)
        }

    @Test
    fun `beside masks of two others only these can be improved, and masks without them leave room`() =
        runTest {
            masks = listOf(Mask(subject = SKY), Mask(subject = TWO))
            val search = search()
            follow(search)
            assertEquals(listOf(false, false, true), search.choices.map { it.isFree })
            assertEquals(TWO, search.subject)
            masks = improved(TWO, listOf(Mask(subject = SKY)))
            settle()
            assertEquals("another takes its place", listOf(true, true, true), search.choices.map { it.isFree })
        }

    @Test
    fun `masks of somebody else and of the sky leave no room`() =
        runTest {
            masks = listOf(Mask(subject = SKY), Mask(subject = DOG))
            val search = search()
            follow(search)
            assertEquals(Sought.Full to null, search.sought to search.subject)
            masks = listOf(Mask(subject = SKY))
            settle()
            assertEquals(EVERYONE, search.subject)
        }

    @Test
    fun `without anybody it is the subject, once somebody asks`() =
        runTest {
            persons = { NOBODY }
            val search = search()
            follow(search)
            assertEquals(Sought.Unasked to SubjectKind.SUBJECT, search.sought to search.kind)
            assertEquals(listOf(SubjectKind.PERSON), asked)
            search.ask()
            settle()
            assertEquals(Sought.Found(DOG, STARTS), search.sought)
            assertEquals(listOf(SubjectKind.PERSON, SubjectKind.SUBJECT), asked)
        }

    @Test
    fun `there may be no clear subject either`() =
        runTest {
            persons = { NOBODY }
            dog = { null }
            val search = search()
            follow(search)
            search.ask()
            settle()
            assertEquals(Sought.None to SubjectKind.SUBJECT, search.sought to search.kind)
        }

    @Test
    fun `a mask tells where the subject is, but not in a photo with persons`() =
        runTest {
            masks = listOf(Mask(subject = DOG))
            val search = search()
            follow(search)
            assertEquals(EVERYONE, search.subject)
            persons = { NOBODY }
            val other = search()
            follow(other)
            assertEquals(Sought.Found(DOG, STARTS), other.sought)
            masks = emptyList()
            settle()
            assertEquals(Sought.Found(DOG, STARTS), other.sought)
            assertEquals(listOf(SubjectKind.PERSON, SubjectKind.PERSON), asked)
        }

    @Test
    fun `what failed is tried again when the user asks`() =
        runTest {
            persons = { throw broken }
            val search = search()
            follow(search)
            assertEquals(Sought.Failed(SubjectProblem.OFFLINE) to 1, search.sought to asked.size)
            persons = { NOBODY }
            dog = { throw broken }
            search.ask()
            settle()
            assertEquals(Sought.Failed(SubjectProblem.OFFLINE) to SubjectKind.SUBJECT, search.sought to search.kind)
            dog = { DOG.map }
            reads = { throw broken }
            search.ask()
            settle()
            assertEquals(Sought.Failed(SubjectProblem.OFFLINE) to DOG, search.sought to search.subject)
            reads = { STARTS }
            search.ask()
            settle()
            assertEquals(Sought.Found(DOG, STARTS), search.sought)
            assertEquals("each only as often as needed", 4, asked.size)
        }

    @Test
    fun `next to nothing of somebody is nothing to improve`() =
        runTest {
            reads = { null }
            val search = search()
            follow(search)
            assertEquals(Sought.None to SubjectKind.PERSON, search.sought to search.kind)
        }

    @Test
    fun `a server that tells nobody apart is not asked, and what the photo has stays`() =
        runTest {
            level = PersonLevel(isFound = false, hasEveryone = true)
            val search = search()
            follow(search)
            assertNull(search.sought)
            masks = improved(EVERYONE)
            settle()
            assertEquals(Sought.Found(EVERYONE, STARTS), search.sought)
            masks = emptyList()
            settle()
            assertEquals(EVERYONE to emptyList<SubjectKind>(), search.subject to asked)
        }

    @Test
    fun `a server that stopped is asked what it does, and they give way`() =
        runTest {
            persons = { throw ApiException.Refused(409, "subjects_disabled", emptyList(), null, "") }
            val search = search()
            follow(search)
            assertEquals(Sought.Failed(SubjectProblem.DISABLED) to 1, search.sought to gone)
            level = PersonLevel(isFound = false, hasEveryone = true)
            settle()
            assertNull(search.sought)
        }

    @Test
    fun `a turn of the phone keeps who was chosen and what was asked for`() =
        runTest {
            persons = { NOBODY }
            val first = search()
            val job = follow(first)
            first.ask()
            settle()
            job.cancel()
            persons = { NOBODY }
            val second = search()
            follow(second)
            assertEquals(Sought.Found(DOG, STARTS), second.sought)
            persons = { BOTH }
            held.value = TWO
            val third = search()
            follow(third)
            assertEquals(TWO, third.subject)
        }
}
