package elea.core

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ShapesTest {
    private val line = Mask(Gradient(Place(0.5, 0.1), Place(0.5, 0.4)))
    private val round = Mask(circle = Circle(Place(0.5, 0.375), Place(0.2, 0.1), feather = 50.0))
    private val painted = Mask(strokes = listOf(BrushStroke(0.1, 50.0, points = listOf(Place(0.5, 0.5)))))
    private val exposed = line.copy(adjustments = mapOf("exposure" to 1.0), brightness = BrightnessRange(0.0, 40.0))

    @Test
    fun `a further shape is the same alone, and joins the others as it is told`() {
        val mask = Joining.entries.fold(exposed) { mask, joining -> mask.withFurther(round, joining) }
        assertEquals(Joining.entries, mask.parts.map { it.joining })
        assertEquals(
            listOf(false to false, true to false, true to true),
            mask.parts.map { it.subtracts to it.inverted },
        )
        assertEquals(line to round, mask.shapeAt(0) to mask.shapeAt(1))
        assertNull(mask.shapeAt(4))
        assertEquals(
            "whatever it was before",
            listOf(Joining.WITHIN, Joining.ADD, Joining.WITHIN),
            mask
                .joinedAs(1, Joining.WITHIN)
                .joinedAs(2, Joining.ADD)
                .parts
                .map { it.joining },
        )
        assertEquals("nothing is before the first", mask, mask.joinedAs(0, Joining.WITHIN))
        assertEquals(listOf(Joining.ADD, Joining.WITHIN), mask.withoutPart(2).parts.map { it.joining })
        assertEquals(mask, mask.withoutPart(0))
    }

    @Test
    fun `a changed shape leaves the others, the ranges and what it does as they are`() {
        val mask = exposed.withFurther(round, Joining.SUBTRACT)
        val first = mask.withShape(0, painted.copy(inverted = true))
        assertEquals(mask.copy(gradient = null, strokes = painted.strokes, inverted = true), first)
        val second = mask.withShape(1, painted.copy(inverted = true))
        assertEquals(exposed.withFurther(painted, Joining.WITHIN), second)
        assertEquals(mask, mask.withShape(2, painted))
    }

    @Test
    fun `shapes are numbered where the rest does not tell them apart`() {
        val mask =
            line
                .withFurther(line, Joining.SUBTRACT)
                .withFurther(round, Joining.ADD)
                .withFurther(line, Joining.SUBTRACT)
        val turned = mask.withShape(2, round.copy(inverted = true)).copy(inverted = true)
        assertEquals(
            listOf(
                ShapeName(MaskKind.GRADIENT, null, null, isAround = true),
                ShapeName(MaskKind.GRADIENT, Joining.SUBTRACT, 1, isAround = false),
                ShapeName(MaskKind.CIRCLE, Joining.ADD, null, isAround = true),
                ShapeName(MaskKind.GRADIENT, Joining.SUBTRACT, 2, isAround = false),
            ),
            turned.shapeNames,
        )
        assertEquals(listOf(true, false, true, false, false), List(5, turned::isAround))
        assertEquals("what it is only within", false, round.withFurther(round, Joining.WITHIN).isAround(1))
    }

    @Test
    fun `a subject is called the background only where that is what it adds`() {
        val subject = Mask(subject = Subject("0a".repeat(32)))
        val background = subject.copy(inverted = true)
        assertEquals(MaskKind.SUBJECT to MaskKind.BACKGROUND, subject.kind to background.kind)
        assertEquals(MaskKind.SUBJECT, background.opposite().kind)
        val mask =
            line
                .withFurther(subject, Joining.ADD)
                .withFurther(background, Joining.ADD)
                .withFurther(subject, Joining.SUBTRACT)
                .withFurther(subject, Joining.WITHIN)
                .withFurther(subject, Joining.ADD)
        assertEquals(
            listOf(
                Triple(MaskKind.GRADIENT, null, null),
                Triple(MaskKind.SUBJECT, Joining.ADD, 1),
                Triple(MaskKind.BACKGROUND, Joining.ADD, null),
                Triple(MaskKind.SUBJECT, Joining.SUBTRACT, null),
                Triple(MaskKind.SUBJECT, Joining.WITHIN, null),
                Triple(MaskKind.SUBJECT, Joining.ADD, 2),
            ),
            mask.shapeNames.map { Triple(it.kind, it.joining, it.number) },
        )
        assertEquals("a background says it by its name", List(6) { false }, mask.shapeNames.map { it.isAround })
        assertEquals(listOf(false, false, true, false, false, false), List(6, mask::isAround))
        assertEquals(
            "what lies around it is what is left",
            MaskKind.SUBJECT,
            mask.joinedAs(2, Joining.SUBTRACT).shapeNames[2].kind,
        )
        assertEquals(background, mask.shapeAt(2))
        assertEquals(mask, mask.withShape(1, subject))
        assertEquals(
            "one that is only within it never is",
            subject,
            line.withFurther(background, Joining.SUBTRACT).shapeAt(1),
        )
    }

    @Test
    fun `it is told what is in the way of more`() {
        val large = (1..MOST_PARTS).fold(line) { mask, _ -> mask.withFurther(round, Joining.ADD) }
        assertNull(emptyList<Mask>().fullForMask())
        assertEquals(Full.MASKS, List(MOST_MASKS) { line }.fullForMask())
        assertNull(List(MOST_MASKS) { line }.fullForShape(line))
        assertEquals(Full.PARTS, listOf(large).fullForShape(large))
        assertEquals("a copy of it", Full.SHAPES, listOf(large, large, line).fullForMask(MOST_PARTS + 1))
        assertNull(listOf(large, large, line).fullForMask())
        assertEquals(Full.SHAPES to Full.SHAPES, List(3) { large }.let { it.fullForMask() to it.fullForShape(line) })
    }

    @Test
    fun `the sky is called so, and what is around it by a name of its own`() {
        val sky = Mask(subject = Subject("0b".repeat(32), SubjectKind.SKY))
        assertEquals(MaskKind.SKY to MaskKind.AROUND_SKY, sky.kind to sky.opposite().kind)
        val mask = line.withFurther(sky.opposite(), Joining.ADD).withFurther(sky, Joining.WITHIN)
        assertEquals(listOf(MaskKind.GRADIENT, MaskKind.AROUND_SKY, MaskKind.SKY), mask.shapeNames.map { it.kind })
    }

    @Test
    fun `what is found already is used again, and a third subject has no room`() {
        fun of(
            map: String,
            kind: SubjectKind = SubjectKind.SUBJECT,
        ) = Mask(subject = Subject(map.repeat(32), kind))
        val (cat, dog, sky) = listOf(of("0a"), of("0b"), of("0c", SubjectKind.SKY))
        val one = listOf(line, cat)
        assertEquals(cat.subject to null, one.subjectOf(SubjectKind.SUBJECT) to one.subjectOf(SubjectKind.SKY))
        assertEquals(SubjectKind.entries.map { null }, SubjectKind.entries.map { one.fullForSubject(it) })
        assertEquals(
            "a further shape of one that is of something",
            listOf(null) + List(3) { Full.OTHER_SUBJECT },
            SubjectKind.entries.map { one.fullForSubject(it, cat) },
        )
        assertEquals(SubjectKind.entries.map { null }, SubjectKind.entries.map { one.fullForSubject(it, line) })
        val two = listOf(line, cat, dog)
        assertEquals("its own", dog.subject, two.subjectOf(SubjectKind.SUBJECT, dog))
        assertEquals("the first one", cat.subject, two.subjectOf(SubjectKind.SUBJECT, line))
        assertEquals(
            listOf(null) + List(3) { Full.SUBJECTS },
            SubjectKind.entries.map { two.fullForSubject(it) },
        )
        assertEquals(
            listOf(null, null, Full.SUBJECTS, Full.SUBJECTS),
            SubjectKind.entries.map { listOf(cat, sky).fullForSubject(it) },
        )
    }

    @Test
    fun `a person is never taken for another one`() {
        fun of(map: String) = Subject(map.repeat(32), SubjectKind.PERSON)
        val (ann, ben, cleo) = listOf(of("0a"), of("0b"), of("0c"))
        val one = listOf(line, Mask(subject = ann))
        assertEquals(MaskKind.PERSON to MaskKind.AROUND_PERSON, one[1].kind to one[1].opposite().kind)
        assertNull("who it is for is not known", one.subjectOf(SubjectKind.PERSON))
        assertNull(one.subjectOf(SubjectKind.PERSON, one[1]))
        assertEquals("a further shape of them", Full.OTHER_SUBJECT, one.fullForSubject(ann, one[1]))
        assertEquals(listOf(null, null), listOf(ann, ben).map { one.fullForSubject(it, line) })
        val two = one + Mask(subject = ben)
        assertNull("one of the two can be had again", two.fullForSubject(SubjectKind.PERSON))
        assertEquals(listOf(null, null, Full.SUBJECTS), listOf(ann, ben, cleo).map { two.fullForSubject(it) })
    }
}
