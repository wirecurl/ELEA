package elea.engine

import elea.core.Full
import elea.core.Mask
import elea.core.Subject
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** What of a photo is improved. Each may have one improvement beside that of the other. */
public enum class Improved {
    SKY,

    /** All persons, one of them or what else the photo is of. */
    SUBJECT,
}

/** What can be made of it at a touch, in the order in which that is offered, by the keys of `improvements.json`. */
@Serializable
public enum class Improvement(
    public val improved: Improved,
) {
    @SerialName("bluer")
    BLUER(Improved.SKY),

    @SerialName("dramatic")
    DRAMATIC(Improved.SKY),

    @SerialName("evening")
    EVENING(Improved.SKY),

    @SerialName("brighter")
    BRIGHTER(Improved.SUBJECT),

    @SerialName("standOut")
    STAND_OUT(Improved.SUBJECT),

    @SerialName("greyAround")
    GREY_AROUND(Improved.SUBJECT),
}

/** Why one does not suit a photo. */
@Serializable
public enum class Unsuited {
    @SerialName("white")
    WHITE,

    @SerialName("dark")
    DARK,

    @SerialName("glowing")
    GLOWING,

    @SerialName("noBlue")
    NO_BLUE,

    @SerialName("noClouds")
    NO_CLOUDS,

    @SerialName("onlyBlue")
    ONLY_BLUE,

    @SerialName("greenish")
    GREENISH,

    @SerialName("alone")
    ALONE,

    @SerialName("colourless")
    COLOURLESS,
}

/** How strong an [improvement] begins in a photo, or why it does not suit it. */
@Serializable
public data class Start(
    val improvement: Improvement,
    /** In percent; null for one that is [unsuited]. */
    val strength: Int? = null,
    val unsuited: Unsuited? = null,
)

/** An [improvement] that a photo has. */
@Serializable
public data class LaidImprovement(
    val improvement: Improvement,
    /** In percent, from 1 on. */
    val strength: Int,
    /** What it is of. */
    val subject: Subject,
    /** Which of the masks of the photo are its own. */
    val masks: List<Int>,
)

/**
 * How strong each improvement of the sky, or else of a subject, begins in a photo whose [pixels] without its edit are
 * these, small and in sRGB, and in which the server [found] it. Null when nothing of it is clearly there.
 */
public fun startsOf(
    pixels: Pixels,
    found: Cells,
    improved: Improved,
): List<Start>? =
    Native
        .improvementStarts(
            pixels.bytes,
            pixels.width,
            pixels.height,
            found.bytes,
            found.width,
            found.height,
            improved == Improved.SKY,
        )?.let { FORMAT.decodeFromString(it) }

/** The improvements these masks of an edit are that starts from a [base]. */
public fun List<Mask>.improvements(base: Base): Map<Improved, LaidImprovement> {
    if (none { it.subject != null }) return emptyMap()
    val found = FORMAT.decodeFromString<List<LaidImprovement?>>(Native.improvementsIn(unpainted.text, base.isLight))
    return Improved.entries
        .zip(found)
        .mapNotNull { (improved, laid) -> laid?.let { improved to it } }
        .toMap()
}

/** What comes of laying an improvement on a photo: its [masks], or of what it has no more room. */
@Serializable
public data class Laying(
    val masks: List<Mask> = emptyList(),
    val full: Full? = null,
)

/**
 * These masks of an edit that starts from a [base] with this much of an [improvement] of the [subject] in the place of
 * the one they have of the same, or with none for null. Masks that were made by hand stay.
 */
public fun List<Mask>.withImprovement(
    improvement: Improvement?,
    strength: Int,
    subject: Subject,
    base: Base,
): Laying {
    val key = improvement?.let { FORMAT.encodeToString(it) }
    val text = Native.withImprovementOf(unpainted.text, FORMAT.encodeToString(subject), key, strength, base.isLight)
    val laid = FORMAT.decodeFromString<Laying>(text)
    val own = filter { it.subject == null }.iterator()
    return laid.copy(masks = laid.masks.map { if (it.subject == null) own.next() else it })
}

/**
 * These without what is painted, where no improvement can have a part in it: handing that over takes longer than a frame
 * when there is much of it.
 */
private val List<Mask>.unpainted: List<Mask>
    get() =
        map { mask ->
            if (mask.subject != null) return@map mask
            mask.copy(strokes = emptyList(), parts = mask.parts.map { it.copy(strokes = emptyList()) })
        }

private val List<Mask>.text: String get() = FORMAT.encodeToString(this)
