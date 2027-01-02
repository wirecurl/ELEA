package elea.android.ui.photos.edit

import androidx.compose.ui.geometry.Offset
import elea.core.Full
import elea.core.Mask
import elea.core.MaskKind
import elea.core.PhotoPerson
import elea.core.PhotoSize
import elea.core.Place
import elea.core.Subject
import elea.core.SubjectKind
import elea.engine.Cells
import elea.engine.CropBox
import elea.engine.PhotoDraft
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private val PHOTO = PhotoSize(400, 300)
private const val ALL = -1

/** Somebody in a photo of 40 by 30 cells who has those that are [theirs]. */
internal fun person(
    name: String,
    left: Double,
    width: Double = 0.2,
    theirs: (Int, Int) -> Byte = { x, _ -> if (x / 40.0 in left..<left + width) ALL.toByte() else 0 },
) = FoundPerson(
    PhotoPerson(name.repeat(32), left, top = 0.0, width, height = 1.0),
    Cells(40, ByteArray(40 * 30) { theirs(it % 40, it / 40) }),
)

/** How the persons of a photo are chosen from: where each is, and who is where. */
class PersonsTest {
    private val somebody = PhotoPerson("0a".repeat(32), left = 0.1, top = 0.2, width = 0.2, height = 0.6)

    private fun assertBox(
        expected: CropBox,
        actual: CropBox,
    ) = listOf(CropBox::left, CropBox::top, CropBox::width, CropBox::height).forEach {
        assertEquals("${it.name} of $actual", it(expected), it(actual), 1e-6)
    }

    @Test
    fun `the frame around somebody goes with the photo as it is turned and mirrored`() {
        val draft = PhotoDraft(PHOTO)
        assertBox(CropBox(40.0, 60.0, 80.0, 180.0), somebody.frameIn(draft))
        assertBox(CropBox(280.0, 60.0, 80.0, 180.0), somebody.frameIn(draft.flipped()))
        assertBox(CropBox(60.0, 40.0, 180.0, 80.0), somebody.frameIn(draft.turned(1)))
        val low = somebody.copy(top = 0.0, height = 0.5)
        assertBox(CropBox(150.0, 40.0, 150.0, 80.0), low.frameIn(draft.turned(1)))
        assertBox(CropBox(0.0, 40.0, 150.0, 80.0), low.frameIn(draft.turned(1).flipped()))
    }

    @Test
    fun `a cut-out shows head and shoulders of somebody tall, and all of anybody else`() {
        val tall = CropBox(10.0, 100.0, 60.0, 400.0)
        assertBox(CropBox(10.0, 93.6, 60.0, 80.0), tall.cutOut(0.75))
        assertBox(CropBox(10.0, 0.0, 60.0, 80.0), tall.copy(top = 2.0).cutOut(0.75))
        val wide = CropBox(10.0, 100.0, 200.0, 90.0)
        assertEquals(wide, wide.cutOut(0.75))
    }

    @Test
    fun `who is at a place is who has most of it, and nobody beside them`() {
        val (left, right) = person("0a", 0.1, 0.4) to person("0b", 0.4, 0.3)
        val both = listOf(left, right)
        assertEquals(left, both.at(Place(0.2, 0.3)))
        assertEquals(right, both.at(Place(0.6, 0.3)))
        assertNull(both.at(Place(0.9, 0.3)))
        for (outside in listOf(Place(-0.01, 0.3), Place(1.01, 0.3), Place(0.2, -0.01), Place(0.2, 0.76))) {
            assertNull("$outside", both.at(outside))
        }
        val faint = person("0c", 0.0) { _, _ -> 127 }
        assertNull("not so much of it", listOf(faint).at(Place(0.2, 0.3)))
        val more = person("0d", 0.0) { _, _ -> 200.toByte() }
        assertEquals(left, listOf(more, left).at(Place(0.2, 0.3)))
        assertNull(emptyList<FoundPerson>().at(Place(0.2, 0.3)))
    }

    @Test
    fun `the letter of somebody is on them, also where the middle of them is not`() {
        val (x, y) = checkNotNull(person("0a", 0.1).middle)
        assertEquals(0.2, x, 0.02)
        assertEquals(0.375, y, 0.02)
        val apart = person("0b", 0.0) { x, _ -> if (x < 4 || x > 30) ALL.toByte() else 0 }
        assertEquals(apart, listOf(apart).at(checkNotNull(apart.middle)))
        assertNull(person("0c", 0.0) { _, _ -> 0 }.middle)
    }

    private val state = EditorState(Step(PhotoDraft(PHOTO)))
    private val tool = MaskTool(state)
    private val chosen = mutableListOf<FoundPerson>()

    private fun choiceOf(vararg persons: Pair<FoundPerson, Boolean>) =
        PersonChoice(
            persons.map { (person, isFree) ->
                PersonChoice.Choosable(person, person.person.frameIn(state.draft), isFree)
            },
            isAround = false,
            onChoose = { chosen += it },
            onStop = {},
        )

    @Test
    fun `a tap on the photo chooses who is there, and a drag nothing at all`() {
        val (ann, ben) = person("0a", 0.0) to person("0b", 0.5)
        val choice = choiceOf(ann to true, ben to false)
        val map = StageMap(state.draft, Placement(2f, Offset(10f, 20f)))
        val reach = MaskReach(1f, 1f, 1f)
        assertTrue("no dial turns meanwhile", choice.takesAll)
        assertNull(choice.strokeAt(Offset(50f, 100f), map, reach))
        for (elsewhere in listOf(Offset(500f, 100f), Offset(300f, 100f), Offset(5f, 100f))) {
            assertTrue("$elsewhere", choice.tap(elsewhere, map, reach))
        }
        assertEquals("nobody, nobody who can be chosen, and beside the photo", emptyList<FoundPerson>(), chosen)
        choice.tap(Offset(50f, 100f), map, reach)
        assertEquals(listOf(ann), chosen)
    }

    @Test
    fun `letters go from left to right as the photo lies`() {
        assertEquals(listOf("A", "B", "J"), listOf(0, 1, 9).map(::letterOf))
    }

    @Test
    fun `masks of two persons leave no room for a third one, but for those two`() {
        val persons = listOf(person("0a", 0.0), person("0b", 0.3), person("0c", 0.6))
        persons.take(2).forEach { assertNull(tool.addSubject(it.subject, isAround = false)) }
        assertEquals(listOf(null, null, Full.SUBJECTS), persons.map { tool.fullFor(it.subject, joins = false) })
        assertEquals(Full.SUBJECTS, tool.addSubject(persons[2].subject, isAround = true))
        assertNull(tool.addSubject(persons[0].subject, isAround = true))
        assertEquals(
            listOf(MaskKind.PERSON to 1, MaskKind.PERSON to 2, MaskKind.AROUND_PERSON to 1),
            tool.names.map { it.kind to it.number },
        )
        assertEquals(Mask(subject = Subject("0a".repeat(32), SubjectKind.PERSON), inverted = true), tool.mask)
    }
}
