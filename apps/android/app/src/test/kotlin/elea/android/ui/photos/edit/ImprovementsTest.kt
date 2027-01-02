package elea.android.ui.photos.edit

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.snapshots.Snapshot
import elea.android.R
import elea.core.ApiException
import elea.core.Full
import elea.core.MOST_MASKS
import elea.core.Mask
import elea.core.MaskKind
import elea.core.PhotoPerson
import elea.core.PhotoPersons
import elea.core.PhotoSize
import elea.core.Subject
import elea.core.SubjectKind
import elea.engine.Base
import elea.engine.Improved
import elea.engine.Improvement
import elea.engine.PhotoDraft
import elea.engine.Start
import elea.engine.Unsuited
import elea.engine.improvements
import elea.engine.withImprovement
import elea.store.FINDS_SKY
import elea.store.FINDS_SUBJECTS
import elea.store.SKY_SINCE
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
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
private val EVERYONE = Subject("0e".repeat(32), SubjectKind.EVERYONE)
private val ONE = PhotoPerson("0c".repeat(32), 0.1, 0.1, 0.2, 0.8)
private val TWO = PhotoPerson("0d".repeat(32), 0.6, 0.1, 0.2, 0.8)
private val PhotoPerson.subject get() = Subject(map, SubjectKind.PERSON)

@OptIn(ExperimentalCoroutinesApi::class)
class ImprovementsTest {
    private val state = EditorState(Step(PhotoDraft(PhotoSize(400, 300))))
    private val tool = MaskTool(state)
    private val starts =
        listOf(
            Start(Improvement.BLUER, 75),
            Start(Improvement.DRAMATIC, unsuited = Unsuited.NO_CLOUDS),
            Start(Improvement.EVENING, 60),
        )
    private val somebodyStarts = listOf(Start(Improvement.BRIGHTER, 45), Start(Improvement.STAND_OUT, 60))
    private var found: () -> String? = { SKY.map }
    private var persons = PhotoPersons(emptyList())
    private val held = mutableStateOf<Subject?>(null)

    private fun TestScope.improvements(
        findsSky: Boolean = true,
        follows: Boolean = true,
        findsPersons: Boolean = false,
        part: Part = Part.SKY,
    ): Improvements {
        val work = CoroutineScope(StandardTestDispatcher(testScheduler) + SupervisorJob())
        val finder = PhotoFinder({ found() }, { persons }, { emptyList() }, work)
        val masks = { state.trail.shown.masks }
        val sky = SkySearch(finder, masks, { findsSky }, { starts }, {})
        val somebody =
            SomebodySearch(
                finder,
                masks,
                laid = { masks().improvements(Base.PICTURE)[Improved.SUBJECT] },
                level = { PersonLevel(findsPersons, hasEveryone = true) },
                isHeld = { false },
                asked = mutableStateOf(false),
                held,
                read = { somebodyStarts },
                onGone = {},
            )
        if (follows) {
            backgroundScope.launch { sky.follow() }
            backgroundScope.launch { somebody.follow() }
        }
        return Improvements(state, sky, somebody, mutableStateOf(part)) { null }.also { settle() }
    }

    private fun TestScope.settle() =
        repeat(3) {
            Snapshot.sendApplyNotifications()
            runCurrent()
        }

    private fun Improvements.tap(improvement: Improvement?) = choose(offers.single { it.improvement == improvement })

    private val Improvements.names get() = offers.map { it.improvement }

    private fun laid(
        improvement: Improvement,
        strength: Int,
        before: List<Mask> = emptyList(),
    ) = before.withImprovement(improvement, strength, SKY, Base.PICTURE).masks

    @Test
    fun `what suits the sky is offered, each as strong as it begins`() =
        runTest {
            val improvements = improvements()
            assertEquals(listOf(null, Improvement.BLUER, Improvement.EVENING), improvements.names)
            assertEquals(listOf(Unsuited.NO_CLOUDS), improvements.unsuited)
            improvements.tap(Improvement.BLUER)
            assertEquals(laid(Improvement.BLUER, 75), state.masks)
            assertEquals(Improvement.BLUER to 75, improvements.laid?.run { improvement to strength })
            assertEquals("the tile is what the photo is", state.trail.shown, improvements.offers[1].step)
        }

    @Test
    fun `another one takes its place, and the same one or none takes it away, each in one step`() =
        runTest {
            val improvements = improvements()
            tool.add(MaskKind.CIRCLE)
            val own = state.masks
            improvements.tap(Improvement.BLUER)
            improvements.tap(Improvement.EVENING)
            assertEquals(laid(Improvement.EVENING, 60, own), state.masks)
            assertNull("nothing is gone for it", improvements.gone)
            improvements.tap(Improvement.EVENING)
            assertEquals(own to Improvement.EVENING, state.masks to improvements.gone)
            improvements.tap(null)
            assertNull(improvements.gone)
            state.undo()
            assertEquals(Improvement.EVENING, improvements.laid?.improvement)
            improvements.tap(null)
            assertEquals(own to Improvement.EVENING, state.masks to improvements.gone)
            repeat(3) { state.undo() }
            assertEquals(own, state.masks)
        }

    @Test
    fun `none that is chosen once more is no step`() =
        runTest {
            val improvements = improvements()
            improvements.tap(null)
            assertEquals(1, state.trail.steps.size)
        }

    @Test
    fun `one that was changed by hand is a mask of the user`() =
        runTest {
            val improvements = improvements()
            improvements.tap(Improvement.BLUER)
            val changed = state.masks.map { it.copy(adjustments = it.adjustments + ("contrast" to 12.0)) }
            state.change(changed)
            assertNull(improvements.laid)
            improvements.tap(Improvement.BLUER)
            assertEquals(changed, state.masks.take(changed.size))
            assertTrue(state.masks.size > changed.size)
        }

    @Test
    fun `one that the photo has is offered though it does not suit it, and as strong as it is`() =
        runTest {
            state.change(laid(Improvement.DRAMATIC, 33))
            val improvements = improvements()
            assertEquals(listOf(null, Improvement.BLUER, Improvement.DRAMATIC, Improvement.EVENING), improvements.names)
            improvements.tap(Improvement.EVENING)
            assertEquals("it is no way back", listOf(null, Improvement.BLUER, Improvement.EVENING), improvements.names)
        }

    @Test
    fun `a finger that makes it stronger leaves the tiles as they are`() =
        runTest {
            val improvements = improvements()
            improvements.tap(Improvement.BLUER)
            val offers = improvements.offers
            state.begin()
            state.show(state.now.copy(masks = laid(Improvement.BLUER, 90)))
            assertEquals(90, improvements.laid?.strength)
            assertEquals(offers, improvements.offers)
            state.end()
            assertEquals(state.masks, improvements.offers[1].step?.masks)
        }

    @Test
    fun `while it is looked for all are there, and none can be had`() =
        runTest {
            found = { throw ApiException.Unreachable(IOException("cut off")) }
            val improvements = improvements()
            assertEquals("nothing is known to suit it", emptyList<Improvement>(), improvements.names)
            val quiet = improvements(follows = false)
            assertEquals(Part.SKY to Sought.Searching, quiet.part to quiet.sought)
            val expected = listOf(null) + Improvement.entries.filter { it.improved == Improved.SKY }
            assertEquals(expected, quiet.names)
            assertEquals(listOf(false, true, true, true), quiet.offers.map { it.step == null })
            quiet.tap(Improvement.BLUER)
            assertEquals(emptyList<Mask>(), state.masks)
        }

    @Test
    fun `without room for its masks it says what is full`() =
        runTest {
            repeat(MOST_MASKS) { tool.add(MaskKind.CIRCLE) }
            val improvements = improvements()
            val offer = improvements.offers.single { it.improvement == Improvement.BLUER }
            assertEquals(Full.MASKS to null, offer.full to offer.step)
            improvements.choose(offer)
            assertEquals(MOST_MASKS, state.masks.size)
        }

    @Test
    fun `a server that finds no sky leaves the looks alone, but not with what the photo has`() =
        runTest {
            val improvements = improvements(findsSky = false)
            assertEquals(emptyList<Part>() to Part.PHOTO, improvements.parts to improvements.part)
            state.change(laid(Improvement.BLUER, 75))
            settle()
            assertEquals(listOf(Part.PHOTO, Part.SKY) to Part.SKY, improvements.parts to improvements.part)
            improvements.tap(Improvement.BLUER)
            settle()
            assertEquals("it is known where it is", Part.SKY, improvements.part)
        }

    @Test
    fun `somebody is improved beside the sky, and only what is open tells of itself`() =
        runTest {
            persons = PhotoPersons(listOf(ONE, TWO), EVERYONE.map)
            val improvements = improvements(findsPersons = true)
            improvements.tap(Improvement.BLUER)
            assertEquals(Part.entries to emptyList<Somebody>(), improvements.parts to improvements.choices)
            improvements.open(Part.SUBJECT)
            assertEquals(listOf(null, Improvement.BRIGHTER, Improvement.STAND_OUT), improvements.names)
            assertEquals(null to 3, improvements.laid to improvements.choices.size)
            improvements.tap(Improvement.BRIGHTER)
            assertEquals(EVERYONE to 45, improvements.laid?.run { subject to strength })
            improvements.open(Part.SKY)
            assertEquals(Improvement.BLUER, improvements.laid?.improvement)
            improvements.open(Part.PHOTO)
            assertEquals(null to emptyList<Improvement>(), improvements.laid to improvements.names)
        }

    @Test
    fun `an improvement goes over to who is chosen in one step, as strong as it is`() =
        runTest {
            persons = PhotoPersons(listOf(ONE, TWO), EVERYONE.map)
            val improvements = improvements(findsPersons = true, part = Part.SUBJECT)
            improvements.choose(improvements.choices[2])
            settle()
            assertEquals("nothing is there to go over", 1, state.trail.steps.size)
            improvements.tap(Improvement.STAND_OUT)
            state.change(state.masks.withImprovement(Improvement.STAND_OUT, 80, TWO.subject, Base.PICTURE).masks)
            improvements.choose(improvements.choices[1])
            settle()
            assertEquals(
                Triple(Improvement.STAND_OUT, 80, ONE.subject),
                improvements.laid?.run { Triple(improvement, strength, subject) },
            )
            assertEquals(ONE.subject, improvements.chosen)
            state.undo()
            settle()
            assertEquals(TWO.subject, improvements.chosen)
            val steps = state.trail.steps.size
            improvements.choose(improvements.choices[2])
            assertEquals("they have it already", steps, state.trail.steps.size)
        }

    @Test
    fun `only an admin is told what is missing, and only where the server could draw it`() {
        assertEquals(R.string.edit_improve_off, lackOf(SKY_SINCE, finding = 0, isAdmin = true))
        assertEquals(R.string.edit_improve_not_ready, lackOf(SKY_SINCE, FINDS_SUBJECTS, isAdmin = true))
        assertNull(lackOf(SKY_SINCE, FINDS_SKY, isAdmin = true))
        assertNull(lackOf(SKY_SINCE, finding = 0, isAdmin = false))
        assertNull(lackOf(SKY_SINCE - 1, finding = 0, isAdmin = true))
    }
}
