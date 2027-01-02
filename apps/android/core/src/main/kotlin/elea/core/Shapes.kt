package elea.core

import kotlinx.serialization.Serializable

/** What a shape of a mask is called. */
public data class ShapeName(
    val kind: MaskKind,
    /** Null for the first one, which there is nothing before. */
    val joining: Joining?,
    /** Among those of the same name, from 1 on; null when it is the only one. */
    val number: Int?,
    /** Whether what it stands for is all around it, unless its kind says so already. */
    val isAround: Boolean,
)

/** What is in the way of a further mask or shape. */
@Serializable
public enum class Full {
    /** There are as many masks as can be. */
    MASKS,

    /** The mask has as many shapes as one can have. */
    PARTS,

    /** All masks together have as many as they can. */
    SHAPES,

    /** The masks of the photo are of as many subjects as can be. */
    SUBJECTS,

    /** The mask is of a subject of another kind, and can be of no second one. */
    OTHER_SUBJECT,
}

public val MaskPart.joining: Joining
    get() =
        when {
            !subtracts -> Joining.ADD
            inverted -> Joining.WITHIN
            else -> Joining.SUBTRACT
        }

private fun MaskPart.joinedAs(joining: Joining) =
    copy(subtracts = joining != Joining.ADD, inverted = joining == Joining.WITHIN)

/** The shape at an [index] as a mask of its own, 0 being that of the mask itself; null where there is none. */
public fun Mask.shapeAt(index: Int): Mask? =
    if (index == 0) {
        Mask(gradient, circle, subject, strokes, inverted)
    } else {
        parts.getOrNull(index - 1)?.run { Mask(gradient, circle, subject, strokes, inverted) }
    }

/** With this [shape], given as a mask of its own, in the place of one it has. It does the same to those before it. */
public fun Mask.withShape(
    index: Int,
    shape: Mask,
): Mask =
    if (index == 0) {
        shape.let { copy(it.gradient, it.circle, it.subject, it.strokes, it.inverted) }
    } else {
        withPart(index) { shape.run { MaskPart(it.subtracts, inverted, gradient, circle, subject, strokes) } }
    }

private fun Mask.withPart(
    index: Int,
    change: (MaskPart) -> MaskPart,
) = copy(parts = parts.mapIndexed { at, part -> if (at == index - 1) change(part) else part })

/** With a further [shape], given as a mask of its own. Only one that is added may be all around what it stands for. */
public fun Mask.withFurther(
    shape: Mask,
    joining: Joining,
): Mask {
    val part = shape.run { MaskPart(false, false, gradient, circle, subject, strokes) }.joinedAs(joining)
    return copy(parts = parts + part.copy(inverted = part.inverted || (joining == Joining.ADD && shape.inverted)))
}

/** With one of its further shapes doing something else to those before it. */
public fun Mask.joinedAs(
    index: Int,
    joining: Joining,
): Mask = withPart(index) { it.joinedAs(joining) }

public fun Mask.withoutPart(index: Int): Mask = copy(parts = parts.filterIndexed { at, _ -> at != index - 1 })

/**
 * Whether what the shape at an [index] stands for is all around it: one that is added and inverted. What lies around one
 * that takes away or that the mask is only within is still what is not painted.
 */
public fun Mask.isAround(index: Int): Boolean =
    if (index == 0) inverted else parts.getOrNull(index - 1)?.run { inverted && !subtracts } == true

/** Of what kind the shape at an [index] is, 0 being that of the mask itself; null where there is none. */
private fun Mask.kindAt(index: Int): MaskKind? = shapeAt(index)?.copy(inverted = isAround(index))?.kind

/** What its shapes are called, with a number where the rest does not tell them apart. */
public val Mask.shapeNames: List<ShapeName>
    get() {
        val joinings = listOf(null) + parts.map { it.joining }
        val names = joinings.mapIndexed { index, joining -> checkNotNull(kindAt(index)) to joining }
        return names.mapIndexed { index, name ->
            val number =
                names.take(index + 1).count { it == name }.takeIf { names.count { other -> other == name } > 1 }
            ShapeName(name.first, name.second, number, isAround(index) && !name.first.isAround)
        }
    }

/** What is in the way of a further mask of so many [shapes]. */
public fun List<Mask>.fullForMask(shapes: Int = 1): Full? = if (size >= MOST_MASKS) Full.MASKS else fullFor(shapes)

/** What is in the way of a further shape of one of these, the [mask]. */
public fun List<Mask>.fullForShape(mask: Mask): Full? = if (mask.parts.size >= MOST_PARTS) Full.PARTS else fullFor(1)

private fun List<Mask>.fullFor(shapes: Int) = Full.SHAPES.takeIf { sumOf { 1 + it.parts.size } + shapes > MOST_SHAPES }

/**
 * What of this [kind] a further mask is of, or a further shape of [one] of these; null while the server has to find it,
 * and for a person, as the user says which one.
 */
public fun List<Mask>.subjectOf(
    kind: SubjectKind,
    one: Mask? = null,
): Subject? {
    if (kind == SubjectKind.PERSON) return null
    return one?.anySubject?.takeIf { it.kind == kind } ?: subjects.firstOrNull { it.kind == kind }
}

/** What is in the way of a further mask that is of this [kind], or of such a shape of [one] of these. */
public fun List<Mask>.fullForSubject(
    kind: SubjectKind,
    one: Mask? = null,
): Full? {
    val own = one?.anySubject
    return when {
        // A further shape of the same person would do nothing, and one of another cannot be.
        own != null -> Full.OTHER_SUBJECT.takeIf { kind == SubjectKind.PERSON || own.kind != kind }

        subjects.size >= MOST_SUBJECTS && subjects.none { it.kind == kind } -> Full.SUBJECTS

        else -> null
    }
}

/** The same for just this [subject]. */
public fun List<Mask>.fullForSubject(
    subject: Subject,
    one: Mask? = null,
): Full? =
    fullForSubject(subject.kind, one)
        ?: Full.SUBJECTS.takeIf { subjects.size >= MOST_SUBJECTS && subject !in subjects }
