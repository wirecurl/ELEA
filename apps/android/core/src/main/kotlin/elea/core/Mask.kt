package elea.core

import kotlinx.serialization.KSerializer
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.builtins.DoubleArraySerializer
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.decodeFromJsonElement

/** The most masks of a photo. */
public const val MOST_MASKS: Int = 8

/** The most parts of a mask beside its own shape, and the most shapes of all masks of a photo together. */
public const val MOST_PARTS: Int = 7
public const val MOST_SHAPES: Int = 24

/** A place in the photo as its file is displayed, in parts of its longer side from its upper left corner. */
@Serializable(PlaceText::class)
public data class Place(
    val x: Double,
    val y: Double,
)

/** Two numbers, as the server has them. */
internal object PlaceText : KSerializer<Place> {
    private val numbers = DoubleArraySerializer()

    override val descriptor: SerialDescriptor = SerialDescriptor("elea.core.Place", numbers.descriptor)

    override fun serialize(
        encoder: Encoder,
        value: Place,
    ) = encoder.encodeSerializableValue(numbers, doubleArrayOf(value.x, value.y))

    override fun deserialize(decoder: Decoder): Place {
        val pair = decoder.decodeSerializableValue(numbers)
        if (pair.size != 2) throw SerializationException("a place has two numbers")
        return Place(pair[0], pair[1])
    }
}

public enum class MaskKind {
    GRADIENT,
    CIRCLE,
    BRUSH,
    SUBJECT,

    /** All around the subject. */
    BACKGROUND,
}

/** A part of a photo with light and colour of its own, as in the protocol crate (`masks.rs`). */
@Serializable
public data class Mask(
    val gradient: Gradient? = null,
    val circle: Circle? = null,
    val subject: Subject? = null,
    val strokes: List<BrushStroke> = emptyList(),
    val inverted: Boolean = false,
    /** Further shapes, which add to it or take away from it in turn. */
    val parts: List<MaskPart> = emptyList(),
    /** Only where the photo is so bright; null for everywhere. */
    val brightness: BrightnessRange? = null,
    /** Only where the photo has such a colour; null for any. */
    val color: TintRange? = null,
    /** What it adds to the light and colour of the photo by the name of each, without those it leaves as they are. */
    val adjustments: Map<String, Double> = emptyMap(),
) {
    val kind: MaskKind
        get() =
            when {
                gradient != null -> MaskKind.GRADIENT
                circle != null -> MaskKind.CIRCLE
                subject != null -> if (inverted) MaskKind.BACKGROUND else MaskKind.SUBJECT
                else -> MaskKind.BRUSH
            }

    /**
     * This one where it is not, within the same ranges: what was added to it is taken away from the rest, and the other way
     * round.
     */
    public fun opposite(): Mask = copy(inverted = !inverted, parts = parts.map { it.copy(subtracts = !it.subtracts) })

    /** Whether it changes nothing yet. */
    val isNeutral: Boolean get() = adjustments.values.all { it == 0.0 }

    /** Whether it changes the exposure of the photo. */
    val isExposed: Boolean get() = adjustments[EXPOSURE].let { it != null && it != 0.0 }

    public companion object {
        private const val EXPOSURE = "exposure"

        /** The names of what a mask can change, in the order in which it is offered. */
        public val AMOUNTS: List<String> =
            listOf(
                EXPOSURE,
                "contrast",
                "highlights",
                "shadows",
                "whites",
                "blacks",
                "temperature",
                "tint",
                "saturation",
                "texture",
                "clarity",
                "dehaze",
            )

        /** The masks in the JSON of an edit; null when there is something about them that this app does not know. */
        public fun allKnown(masks: JsonElement): List<Mask>? =
            try {
                Json.decodeFromJsonElement<List<Mask>>(masks).takeIf { all ->
                    all.size <= MOST_MASKS &&
                        all.subjects.distinct().size <= 1 &&
                        all.sumOf { 1 + it.parts.size } <= MOST_SHAPES &&
                        all.all { it.parts.size <= MOST_PARTS && it.adjustments.keys.all(AMOUNTS::contains) }
                }
            } catch (_: SerializationException) {
                null
            }
    }
}

private val List<Mask>.subjects: List<Subject>
    get() = flatMap { mask -> listOfNotNull(mask.subject) + mask.parts.mapNotNull { it.subject } }

/** The one that masks of a photo are of. All that are of any are of the same. */
public val List<Mask>.subject: Subject? get() = subjects.firstOrNull()

/** A further shape of a mask. One that is taken away and inverted leaves the mask only within it. */
@Serializable
public data class MaskPart(
    val subtracts: Boolean = false,
    val inverted: Boolean = false,
    val gradient: Gradient? = null,
    val circle: Circle? = null,
    val subject: Subject? = null,
    val strokes: List<BrushStroke> = emptyList(),
)

/** What a further shape of a mask does to those before it. */
@Serializable
public enum class Joining {
    ADD,
    SUBTRACT,

    /** Leaves only what lies within it, which is the same as taking away all around it. */
    WITHIN,
}

/** Whole up to a line and fading to nothing at another one. */
@Serializable
public data class Gradient(
    val from: Place,
    val to: Place,
)

@Serializable
public data class Circle(
    val centre: Place,
    /** Half its width and half its height. */
    val radii: Place,
    /** Clockwise, in degrees. */
    val angle: Double = 0.0,
    /** On how many percent of the way to its middle it fades. */
    val feather: Double,
)

/** What the server found a photo to be of. */
@Serializable
public data class Subject(
    /** The SHA-256 of the picture that says where it is. */
    val map: String,
)

@Serializable
public data class BrushStroke(
    val radius: Double,
    val softness: Double,
    val erases: Boolean = false,
    val points: List<Place>,
)

/** How bright the photo is where a mask is, from 0 to 100. */
@Serializable
public data class BrightnessRange(
    val low: Double,
    val high: Double,
    /** Everywhere but there. */
    val inverted: Boolean = false,
) {
    public companion object {
        public val ALL: BrightnessRange = BrightnessRange(0.0, 100.0)
    }
}

/** A colour of the photo that a mask is left in: how red and how yellow it is for its lightness, -100 to 100. */
@Serializable
public data class TintRange(
    val red: Double,
    val yellow: Double,
    /** How different others may be, from 0 to 100. */
    val tolerance: Double,
    /** Everywhere but where the photo has it. */
    val inverted: Boolean = false,
) {
    public companion object {
        /** The tolerance a range begins with. */
        public const val USUAL: Double = 40.0
    }
}
