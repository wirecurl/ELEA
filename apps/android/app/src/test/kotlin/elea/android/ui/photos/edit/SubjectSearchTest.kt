package elea.android.ui.photos.edit

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import elea.android.R
import elea.core.ApiException
import elea.core.Full
import elea.core.Joining
import elea.core.MOST_MASKS
import elea.core.Mask
import elea.core.MaskKind
import elea.core.PhotoSize
import elea.core.Subject
import elea.core.SubjectKind
import elea.core.shapeAt
import elea.core.subjects
import elea.engine.PhotoDraft
import elea.store.FINDS_PERSONS
import elea.store.FINDS_SKY
import elea.store.FINDS_SUBJECTS
import elea.store.PERSONS_SINCE
import elea.store.SKY_SINCE
import elea.store.SUBJECTS_SINCE
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException

private const val MAP = "0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a0a"
private const val SKY = "0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b0b"

@OptIn(ExperimentalCoroutinesApi::class)
class SubjectSearchTest {
    private val state = EditorState(Step(PhotoDraft(PhotoSize(400, 300))))
    private val tool = MaskTool(state)

    /** What the server answers, one after the other. */
    private var answer = CompletableDeferred<String?>()
    private var persons = CompletableDeferred<List<FoundPerson>>()
    private val sought = mutableListOf<SubjectKind>()
    private val asked get() = sought.size
    private var gone = 0
    private var isHeld by mutableStateOf(false)
    private val broken = ApiException.Unreachable(IOException("cut off"))

    private fun TestScope.search(): SubjectSearch {
        val work = CoroutineScope(StandardTestDispatcher(testScheduler) + SupervisorJob())
        val find: suspend (SubjectKind) -> String? = {
            sought += it
            answer.await()
        }
        val findPersons =
            suspend {
                sought += SubjectKind.PERSON
                persons.await()
            }
        val search = SubjectSearch(find, findPersons, { gone += 1 }, work)
        search.show()
        backgroundScope.launch { search.follow(tool) { isHeld || state.isMoving } }
        backgroundScope.launch { search.watch(tool) }
        settle()
        return search
    }

    private fun TestScope.settle() {
        repeat(3) {
            Snapshot.sendApplyNotifications()
            runCurrent()
        }
    }

    private fun refused(code: String) = ApiException.Refused(409, code, emptyList(), null, "")

    private fun TestScope.fail(with: Exception) {
        val last = answer
        answer = CompletableDeferred()
        last.completeExceptionally(with)
        settle()
    }

    private val SubjectSearch.problem get() = (notice as? SubjectSearch.Notice.Problem)?.what

    @Test
    fun `what is found becomes a mask that is chosen and shows where it is`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.SUBJECT)
            settle()
            assertTrue(search.isSearching)
            assertFalse("the photo looks no different for it", search.isAwaited)
            assertFalse(state.isChanged)
            answer.complete(MAP)
            settle()
            assertFalse(search.isSearching)
            assertEquals(listOf(Mask(subject = Subject(MAP))), state.masks)
            assertEquals(0 to true, tool.index to tool.showsArea)
            assertEquals(MaskKind.SUBJECT, search.added)

            search.add(tool, MaskKind.BACKGROUND)
            assertEquals("at once, as it is known", MaskKind.BACKGROUND, state.masks.last().kind)
            assertEquals(MaskKind.BACKGROUND, search.added)
            assertEquals(1, asked)
        }

    @Test
    fun `the sky is looked for apart from the subject, and has its own words`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.SUBJECT)
            answer.complete(MAP)
            settle()
            answer = CompletableDeferred()
            search.add(tool, MaskKind.AROUND_SKY)
            settle()
            assertEquals(SubjectKind.SKY, search.searching)
            fail(refused("model_not_ready"))
            val notice = search.notice as SubjectSearch.Notice.Problem
            assertEquals(R.string.edit_sky_no_model, notice.what.textOf(notice.wanted.finds))
            search.retry(tool)
            answer.complete(SKY)
            settle()
            assertEquals(Mask(subject = Subject(SKY, SubjectKind.SKY), inverted = true), state.masks.last())
            assertEquals(MaskKind.AROUND_SKY, search.added)
            search.add(tool, MaskKind.SKY)
            assertEquals("both are known", 3 to 3, state.masks.size to asked)
            assertEquals(listOf(SubjectKind.SUBJECT, SubjectKind.SKY, SubjectKind.SKY), sought)
        }

    @Test
    fun `a mask that became one of the other kind meanwhile does not take it`() =
        runTest {
            val search = search()
            tool.add(MaskKind.CIRCLE)
            search.add(tool, MaskKind.SKY, Joining.ADD)
            settle()
            tool.addSubject(Subject(MAP), isAround = false, Joining.ADD)
            answer.complete(SKY)
            settle()
            assertEquals(SubjectSearch.Notice.NoRoom(Full.OTHER_SUBJECT), search.notice)
            assertEquals(listOf(Subject(MAP)), state.masks.subjects)
        }

    @Test
    fun `what the server draws and finds is offered, and what is missing is told an admin`() {
        fun offered(
            editing: Int,
            finding: Int,
            isAdmin: Boolean = false,
            vararg masks: Mask,
        ) = offeredBy(editing, finding, masks.toList(), isAdmin)
        val (subject, sky, person) = SubjectKind.entries
        assertEquals(mapOf(subject to true, sky to true), offered(SKY_SINCE, FINDS_SKY))
        assertEquals(mapOf(subject to true), offered(SKY_SINCE, FINDS_SUBJECTS))
        assertEquals(mapOf(subject to true, sky to false), offered(SKY_SINCE, FINDS_SUBJECTS, isAdmin = true))
        assertEquals("one switch for both", mapOf(subject to false), offered(SKY_SINCE, 0, isAdmin = true))
        assertEquals(emptyMap<SubjectKind, Boolean>(), offered(SKY_SINCE, 0))
        assertEquals("an older server", mapOf(subject to true), offered(SKY_SINCE - 1, FINDS_SKY, isAdmin = true))
        assertEquals(emptyMap<SubjectKind, Boolean>(), offered(SUBJECTS_SINCE - 1, FINDS_SKY, isAdmin = true))
        val ofSky = Mask(subject = Subject(SKY, SubjectKind.SKY))
        assertEquals("what is known takes no model", mapOf(sky to true), offered(SKY_SINCE, 0, masks = arrayOf(ofSky)))

        val all = mapOf(subject to true, sky to true, person to true)
        assertEquals(all, offered(PERSONS_SINCE, FINDS_PERSONS))
        assertEquals("an older server", all - person, offered(PERSONS_SINCE - 1, FINDS_PERSONS, isAdmin = true))
        assertEquals(all - person, offered(PERSONS_SINCE, FINDS_SKY))
        assertEquals(all + (person to false), offered(PERSONS_SINCE, FINDS_SKY, isAdmin = true))
        val ofPerson = Mask(subject = Subject(MAP, SubjectKind.PERSON))
        assertEquals(
            "the others are not known",
            emptyMap<SubjectKind, Boolean>(),
            offered(PERSONS_SINCE, 0, masks = arrayOf(ofPerson)),
        )
    }

    private val two = listOf(person("0c", 0.6), person("0d", 0.1))

    private fun TestScope.choosing(
        kind: MaskKind = MaskKind.PERSON,
        joining: Joining? = null,
    ): SubjectSearch {
        val search = search()
        search.add(tool, kind, joining)
        persons.complete(two)
        settle()
        return search
    }

    @Test
    fun `of several persons the user chooses one, from left to right as the photo lies`() =
        runTest {
            val search = choosing(MaskKind.AROUND_PERSON)
            assertFalse("nothing is there yet", search.isSearching || state.isChanged)
            val choice = checkNotNull(choiceOf(search, tool, state))
            assertEquals(two.reversed() to true, choice.persons.map { it.person } to choice.isAround)
            choice.choose(choice.persons[0])
            val subject = Subject("0d".repeat(32), SubjectKind.PERSON)
            assertEquals(listOf(Mask(subject = subject, inverted = true)), state.masks)
            assertEquals(MaskKind.AROUND_PERSON to null, search.added to search.choice)
            assertNull(choiceOf(search, tool, state))

            search.add(tool, MaskKind.PERSON)
            settle()
            assertEquals("which one is for the user to say", 2, asked)
            assertEquals(2, search.choice?.persons?.size)
        }

    @Test
    fun `the persons of a mirrored photo go the other way round`() =
        runTest {
            val search = choosing()
            state.change(state.draft.flipped())
            assertEquals(two, choiceOf(search, tool, state)?.persons?.map { it.person })
        }

    @Test
    fun `nobody and a single person are nothing to choose from`() =
        runTest {
            val search = search()
            for ((found, problem, text) in listOf(
                Triple(emptyList(), SubjectProblem.NONE, R.string.edit_persons_none),
                Triple(two.take(1), SubjectProblem.ALONE, R.string.edit_persons_one),
            )) {
                persons = CompletableDeferred(found)
                search.add(tool, MaskKind.PERSON)
                settle()
                assertNull(search.choice)
                assertEquals(problem to text, search.problem to search.problem?.textOf(SubjectKind.PERSON))
                assertFalse("as it would find no more", problem.passes)
            }
        }

    @Test
    fun `why the persons are not found is told of them`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.PERSON)
            settle()
            assertEquals(SubjectKind.PERSON, search.searching)
            persons.completeExceptionally(refused("model_not_ready"))
            settle()
            assertEquals(R.string.edit_persons_no_model, search.problem?.textOf(SubjectKind.PERSON))
            assertEquals(1, gone)
            persons = CompletableDeferred(two)
            search.retry(tool)
            settle()
            assertEquals(2, search.choice?.persons?.size)
        }

    @Test
    fun `a choice waits for the finger, and for nobody who saves`() =
        runTest {
            val search = search()
            tool.add(MaskKind.CIRCLE)
            search.add(tool, MaskKind.PERSON, Joining.ADD)
            isHeld = true
            persons.complete(two)
            settle()
            assertTrue(search.isSearching)
            assertFalse("who it is to be nobody said yet", search.isAwaited)
            isHeld = false
            settle()
            assertEquals(2, search.choice?.persons?.size)
            assertFalse(search.isAwaited)
            search.choose(tool, two[0])
            assertEquals(two[0].subject, tool.mask?.shapeAt(1)?.subject)
        }

    @Test
    fun `a choice is given up by undoing, by leaving the masks and with the mask it was for`() =
        runTest {
            val search = choosing()
            assertTrue(search.isOpen && search.drop())
            assertNull(search.choice)
            assertFalse(search.isOpen || search.drop())

            search.add(tool, MaskKind.PERSON)
            settle()
            search.dropPersons()
            assertNull(search.choice)

            tool.add(MaskKind.CIRCLE)
            tool.add(MaskKind.GRADIENT)
            search.add(tool, MaskKind.PERSON, Joining.ADD)
            settle()
            assertEquals(2, search.choice?.persons?.size)
            tool.choose(0)
            settle()
            assertNull(search.choice)
            search.choose(tool, two[0])
            assertEquals("too late", emptyList<Subject>(), state.masks.subjects)
        }

    @Test
    fun `leaving the masks gives up the search for persons, and none for the subject`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.PERSON)
            settle()
            search.dropPersons()
            persons.complete(two)
            settle()
            assertFalse(search.isOpen)
            search.add(tool, MaskKind.SUBJECT)
            settle()
            search.dropPersons()
            assertTrue(search.isSearching)
        }

    @Test
    fun `who has no room can be seen and not chosen`() =
        runTest {
            val (first, second) = listOf("0e", "0f").map { Subject(it.repeat(32), SubjectKind.PERSON) }
            tool.addSubject(first, isAround = false)
            tool.addSubject(second, isAround = false)
            persons.complete(two + person("0e", 0.3))
            val search = search()
            search.add(tool, MaskKind.PERSON)
            settle()
            val choice = checkNotNull(choiceOf(search, tool, state))
            assertEquals(listOf(false, true, false), choice.persons.map { it.isFree })
            choice.choose(choice.persons[0])
            assertEquals(2 to true, state.masks.size to (search.choice != null))
            choice.choose(choice.persons[1])
            assertEquals(listOf(first, second), state.masks.subjects)
            assertEquals(3, state.masks.size)
        }

    @Test
    fun `it waits for the finger, whose way would end`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.BACKGROUND)
            isHeld = true
            state.begin()
            answer.complete(MAP)
            settle()
            assertTrue(search.isSearching)
            assertEquals(emptyList<Mask>(), state.masks)
            isHeld = false
            state.end()
            settle()
            assertEquals(MaskKind.BACKGROUND, state.masks.single().kind)
        }

    @Test
    fun `a further shape is for the mask that was chosen, and for no other`() =
        runTest {
            val search = search()
            tool.add(MaskKind.CIRCLE)
            search.add(tool, MaskKind.SUBJECT, Joining.WITHIN)
            settle()
            assertTrue("saving waits for it", search.isAwaited)
            answer.complete(MAP)
            settle()
            assertEquals(
                MAP,
                tool.mask
                    ?.shapeAt(1)
                    ?.subject
                    ?.map,
            )
            assertEquals(1 to 1, state.masks.size to tool.shape)

            state.undo()
            answer = CompletableDeferred()
            tool.add(MaskKind.GRADIENT)
            search.add(tool, MaskKind.SUBJECT, Joining.SUBTRACT)
            settle()
            tool.choose(0)
            settle()
            assertFalse(search.isSearching)
            answer.complete(MAP)
            settle()
            assertTrue(state.masks.all { it.parts.isEmpty() })
        }

    @Test
    fun `given up, it leaves nothing behind`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.SUBJECT)
            settle()
            assertTrue(search.drop())
            assertFalse("there is nothing any more", search.drop())
            answer.complete(MAP)
            settle()
            assertFalse(state.isChanged)
            assertNull(search.notice)
        }

    @Test
    fun `why there is none is said, with what may help`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.SUBJECT)
            answer.complete(null)
            settle()
            assertEquals(SubjectProblem.NONE, search.problem)
            answer = CompletableDeferred()
            for ((code, problem) in listOf(
                "model_not_ready" to SubjectProblem.NO_MODEL,
                "too_many_subjects" to SubjectProblem.BUSY,
                "not_ready" to SubjectProblem.NOT_READY,
                "not_enough_memory" to SubjectProblem.NO_MEMORY,
                "originals_unavailable" to SubjectProblem.AWAY,
                "a_later_code" to SubjectProblem.FAILED,
            )) {
                search.retry(tool)
                settle()
                assertTrue(search.isSearching)
                fail(refused(code))
                assertEquals(code, problem, search.problem)
            }
            assertEquals("only what the models are missing for", 1, gone)
            search.retry(tool)
            settle()
            fail(refused("subjects_disabled"))
            assertEquals(SubjectProblem.DISABLED to 2, search.problem to gone)
            search.goOn()
            assertNull(search.notice)
        }

    @Test
    fun `a connection that breaks in front of the user is a problem`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.SUBJECT)
            settle()
            fail(broken)
            assertEquals(SubjectProblem.OFFLINE, search.problem)
            assertEquals(1, asked)
        }

    @Test
    fun `one that breaks behind another app is asked for again once for each return`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.SUBJECT)
            settle()
            search.hide()
            fail(broken)
            assertEquals("nobody sees it", 1, asked)
            assertTrue(search.isSearching)
            search.show()
            settle()
            assertEquals(2, asked)
            fail(broken)
            assertEquals("the return was used up", SubjectProblem.OFFLINE to 2, search.problem to asked)

            search.retry(tool)
            settle()
            search.hide()
            search.show()
            fail(broken)
            assertEquals("it broke while the app was away, and says so only now", 4, asked)
            answer.complete(MAP)
            settle()
            assertEquals(1, state.masks.size)
        }

    @Test
    fun `a photo that takes no more masks meanwhile says so`() =
        runTest {
            val search = search()
            search.add(tool, MaskKind.SUBJECT)
            settle()
            repeat(MOST_MASKS) { tool.add(MaskKind.CIRCLE) }
            answer.complete(MAP)
            settle()
            assertEquals(SubjectSearch.Notice.NoRoom(Full.MASKS), search.notice)
            assertEquals(MOST_MASKS, state.masks.size)
        }
}
