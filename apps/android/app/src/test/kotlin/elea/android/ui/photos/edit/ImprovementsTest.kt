package elea.android.ui.photos.edit

import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.snapshots.Snapshot
import elea.core.ApiException
import elea.core.Full
import elea.core.MOST_MASKS
import elea.core.Mask
import elea.core.MaskKind
import elea.core.PhotoSize
import elea.core.Subject
import elea.core.SubjectKind
import elea.engine.Base
import elea.engine.Improved
import elea.engine.Improvement
import elea.engine.PhotoDraft
import elea.engine.Start
import elea.engine.Unsuited
import elea.engine.withImprovement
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
    private var found: () -> String? = { SKY.map }

    private fun TestScope.improvements(
        findsSky: Boolean = true,
        follows: Boolean = true,
    ): Improvements {
        val work = CoroutineScope(StandardTestDispatcher(testScheduler) + SupervisorJob())
        val finder = PhotoFinder({ found() }, { emptyList() }, work)
        val sky = SkySearch(finder, { state.trail.shown.masks }, { findsSky }, { starts }, {})
        if (follows) backgroundScope.launch { sky.follow() }
        return Improvements(state, sky, mutableStateOf(Part.PHOTO)) { null }.also { settle() }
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
            improvements.open(Part.SKY)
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
            quiet.open(Part.SKY)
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
            improvements.open(Part.SKY)
            assertEquals(emptyList<Part>() to Part.PHOTO, improvements.parts to improvements.part)
            state.change(laid(Improvement.BLUER, 75))
            settle()
            assertEquals(Part.entries to Part.SKY, improvements.parts to improvements.part)
            improvements.tap(Improvement.BLUER)
            settle()
            assertEquals("it is known where it is", Part.SKY, improvements.part)
        }
}
