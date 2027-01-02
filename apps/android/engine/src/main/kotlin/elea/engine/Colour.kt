package elea.engine

import elea.core.Mask
import kotlinx.serialization.Serializable

/** A number of light and colour, which changes nothing while it is [neutral]. */
public sealed interface Adjustable {
    public val range: ClosedFloatingPointRange<Double>
    public val step: Double
    public val neutral: Double
}

/** In the order of `crates/android`, as are the others here: exposure in stops, the rest in percent. */
public enum class Setting(
    override val range: ClosedFloatingPointRange<Double> = -100.0..100.0,
    override val step: Double = 1.0,
    override val neutral: Double = 0.0,
) : Adjustable {
    EXPOSURE(-5.0..5.0, step = 0.05),
    CONTRAST,
    HIGHLIGHTS,
    SHADOWS,
    WHITES,
    BLACKS,
    EVEN_LIGHT(0.0..100.0),
    TEMPERATURE,
    TINT,
    VIBRANCE,
    SATURATION,
    TEXTURE,
    CLARITY,
    DEHAZE,
    SHARPNESS(0.0..100.0),

    /** How wide the edges are that get sharper, in pixels of the file, and how much contrast an area needs for that. */
    SHARPNESS_RADIUS(0.5..3.0, step = 0.1, neutral = 1.0),
    SHARPNESS_PROTECTION(0.0..100.0, neutral = 30.0),

    /** How much noise goes, from the light and from the colour. */
    NOISE(0.0..100.0),
    COLOUR_NOISE(0.0..100.0),

    /** How dark or bright it makes the corners. */
    VIGNETTE,

    /** How far from the middle a vignette begins, how soft its edge is, and how far it is from a rectangle to a circle. */
    VIGNETTE_MIDPOINT(0.0..100.0, neutral = 50.0),
    VIGNETTE_FEATHER(0.0..100.0, neutral = 50.0),
    VIGNETTE_ROUNDNESS,

    GRAIN(0.0..100.0),

    /** How large grain is as a part of the photo, and how clumped. */
    GRAIN_SIZE(0.0..100.0, neutral = 25.0),
    GRAIN_ROUGHNESS(0.0..100.0, neutral = 50.0),

    /** Whether the grading takes more for shadows or for highlights. */
    BALANCE,

    /** How far the tones of the grading reach into one another. */
    BLENDING(0.0..100.0, neutral = 50.0),
}

public enum class ColourPart {
    HUE,
    SATURATION,
    LUMINANCE,
}

/** The colours around a hue. */
public enum class ColourRange {
    RED,
    ORANGE,
    YELLOW,
    GREEN,
    AQUA,
    BLUE,
    PURPLE,
    MAGENTA,
}

/** What the grading gives a colour to. */
public enum class Tone {
    SHADOWS,
    MIDTONES,
    HIGHLIGHTS,
    ALL,
}

public data class RangePart(
    val of: ColourRange,
    val part: ColourPart,
) : Adjustable {
    override val range: ClosedFloatingPointRange<Double> get() = -100.0..100.0
    override val step: Double get() = 1.0
    override val neutral: Double get() = 0.0
}

/** Its hue is an angle on the colour wheel, which shows only with some saturation. */
public data class TonePart(
    val of: Tone,
    val part: ColourPart,
) : Adjustable {
    override val range: ClosedFloatingPointRange<Double>
        get() =
            when (part) {
                ColourPart.HUE -> 0.0..360.0
                ColourPart.SATURATION -> 0.0..100.0
                ColourPart.LUMINANCE -> -100.0..100.0
            }
    override val step: Double get() = 1.0
    override val neutral: Double get() = 0.0
}

private val Adjustable.number: Int
    get() =
        when (this) {
            is Setting -> ordinal
            is RangePart -> Setting.entries.size + of.ordinal * PARTS + part.ordinal
            is TonePart -> Setting.entries.size + (ColourRange.entries.size + of.ordinal) * PARTS + part.ordinal
        }

private val PARTS = ColourPart.entries.size

/** What a tone curve bends. */
public enum class Channel {
    ALL,
    RED,
    GREEN,
    BLUE,
}

/** A point a tone curve goes through, both from 0 to [END]. */
public data class CurvePoint(
    val x: Double,
    val y: Double,
) {
    public companion object {
        public const val END: Double = 255.0
    }
}

private fun DoubleArray.toPoints() = asList().chunked(2) { (x, y) -> CurvePoint(x, y) }

/** Settings that belong together and are taken back together. */
public enum class Section {
    CURVES,
    RANGES,
    GRADING,
}

/** How a further exposure changes the light of a photo: as the one it has or, where there is none, the newest way. */
@JvmInline
public value class Exposing internal constructor(
    internal val text: String,
)

/** What the masks of a photo change, without where that is: their strokes are long. */
private fun List<Mask>.changes(): String = FORMAT.encodeToString(map { Mask(adjustments = it.adjustments) })

/** Light and [colour] that start from something else, with the [masks] on them. */
public data class Carried(
    val colour: Colour,
    val masks: List<Mask>,
)

/** As Rust tells it. */
@Serializable
private class CarriedText(
    val colour: String,
    val masks: List<Mask>,
)

/**
 * Light and colour of a photo and the style in them, with all that a later version wrote among them. Two are equal when
 * they are saved as the same. Several threads read one at the same time: the controls, and what draws the photo.
 */
public class Colour private constructor(
    /**
     * JSON with `adjustments` and `style` as the server has them, either left out when there is none, and `raw` for the
     * [light][Base.LIGHT].
     */
    public val text: String,
) {
    internal val amounts: DoubleArray by lazy { Native.amounts(text) }

    /** The part of it that is drawn. */
    public val adjustments: String by lazy { Native.adjustments(text) }

    /** What it starts from. */
    public val base: Base by lazy { Base.of(Native.isFromLight(text)) }

    public operator fun get(setting: Adjustable): Double = amounts[setting.number]

    /**
     * With another [value] of a [setting]. The style stays as strong as it is. An exposure changes light as [exposing]
     * says.
     */
    public fun with(
        setting: Adjustable,
        value: Double,
        exposing: Exposing = exposing(emptyList(), editing = 0),
    ): Colour = Colour(Native.withAmount(text, setting.number, value, exposing.text))

    /** How a further exposure changes light in a photo with these [masks], on a server of that level of [editing]. */
    public fun exposing(
        masks: List<Mask>,
        editing: Int,
    ): Exposing = Exposing(Native.exposing(text, masks.changes(), editing))

    /**
     * Made to agree with the [masks] on how exposure changes light, after a change. What was so [before] is that of the
     * state it began with. From the light starts only what [asks][asksForLight] for some.
     */
    public fun settled(
        masks: List<Mask>,
        before: Exposing,
    ): Colour = Colour(Native.settled(text, masks.changes(), before.text))

    /** Whether it or one of the [masks] on it asks for other light than that of the picture. */
    public fun asksForLight(masks: List<Mask>): Boolean = Native.asksForLight(text, masks.changes())

    /** The same numbers for another [base], where they may do something else. */
    public fun startingFrom(base: Base): Colour = Colour(Native.startingFrom(text, base.isLight))

    /** What does the same from another [base], with the [masks] on it, or as close to that as it comes. */
    public fun carried(
        base: Base,
        masks: List<Mask> = emptyList(),
    ): Carried {
        val text = Native.carried(text, masks.changes(), base.isLight)
        val carried = FORMAT.decodeFromString<CarriedText>(text)
        val moved = masks.zip(carried.masks) { mask, to -> mask.copy(adjustments = to.adjustments) }
        return Carried(Colour(carried.colour), moved)
    }

    /**
     * As it is copied to a photo that [had] another light and colour and keeps its [masks], and which [has a RAW][hasRaw]
     * or not.
     */
    public fun copiedTo(
        had: Colour,
        masks: List<Mask>,
        hasRaw: Boolean,
    ): Colour = Colour(Native.copied(text, had.text, masks.changes(), hasRaw))

    /** The points of a tone curve, at least those at its ends. */
    public fun curve(channel: Channel): List<CurvePoint> = Native.curve(text, channel.ordinal).toPoints()

    /** Points of a tone curve close enough to be joined by straight lines. */
    public fun curveLine(channel: Channel): List<CurvePoint> = Native.curveLine(text, channel.ordinal).toPoints()

    /** With the point of a curve at this [index] at [to], or as near as its neighbours allow. */
    public fun withPointMoved(
        channel: Channel,
        index: Int,
        to: CurvePoint,
    ): Colour = Colour(Native.withPointMoved(text, channel.ordinal, index, to.x, to.y))

    /** With one [point] more on a curve; null when there is no room for it. */
    public fun withPoint(
        channel: Channel,
        point: CurvePoint,
    ): Colour? = Native.withPoint(text, channel.ordinal, point.x, point.y)?.let(::Colour)

    /** With one point more where a curve has the most room between two, which bends it no further; null without room. */
    public fun withCurveSplit(channel: Channel): Colour? = Native.withCurveSplit(text, channel.ordinal)?.let(::Colour)

    /** Without the point of a curve at this [index], unless it is one of its ends. */
    public fun withoutPoint(
        channel: Channel,
        index: Int,
    ): Colour = Colour(Native.withoutPoint(text, channel.ordinal, index))

    /** Whether anything in this [section] changes light and colour. */
    public fun has(section: Section): Boolean = Native.has(text, section.ordinal)

    public fun without(section: Section): Colour = Colour(Native.without(text, section.ordinal))

    /** The look, preset or correction in it; null without one. */
    public val style: Style? by lazy {
        Native.style(text)?.let { FORMAT.decodeFromString<Style>(it) }
    }

    /** The style in it for other photos; null without one. */
    public val pattern: Pattern? get() = style?.let { Pattern(checkNotNull(Native.foundStyle(text)), it.isExact) }

    /** What there is of it without the style, as [text]. */
    public val own: String by lazy { Native.own(text) }

    /** With all of a [style] that was fitted to a photo with the same [own], in the place of the one it has. */
    public fun with(
        style: Fitting,
        strength: Double = 100.0,
    ): Colour = Colour(Native.withStyle(text, style.text, strength))

    /**
     * With the style that [pattern] is in the place of its own: unchanged if it is [exact][Pattern.isExact], else fitted
     * by the [thumbnail] to what is [shown] of the photo, on which an exposure changes light as [exposing] says.
     * Null without what that takes, the thumbnail and the [table] that [Pattern.tableFor] names. Takes a while.
     */
    public fun with(
        pattern: Pattern,
        exposing: Exposing,
        shown: Shown? = null,
        thumbnail: Pixels? = null,
        table: LookTable? = null,
    ): Colour? =
        Native
            .withStyleOfAnother(
                text,
                exposing.text,
                pattern.text,
                shown?.geometry,
                shown?.width ?: 0,
                shown?.height ?: 0,
                thumbnail?.bytes,
                thumbnail?.width ?: 0,
                thumbnail?.height ?: 0,
                table?.number ?: 0,
            )?.let(::Colour)

    public fun withoutStyle(): Colour = Colour(Native.withStyle(text, null, 0.0))

    /** With so many percent of its style, if it has one that is [Style.isMixable]. */
    public fun withStrength(percent: Double): Colour = Colour(Native.withStrength(text, percent))

    /** With its style as it is instead of fitted to the photo, as strong as it was. */
    public fun withExactStyle(): Colour = Colour(Native.laidExactly(text))

    /** Whether this app knows all it does. What it does not it cannot show, but keeps. */
    public val isAllKnown: Boolean get() = Native.isAllKnown(text)

    /** What is left to show of it where its look cannot be drawn. */
    public fun withoutLook(): Colour = Colour(Native.withoutLook(text))

    /**
     * What of it a [Development] draws: neither what a [Refining] does before nor the [Vignette] and the [Grain], which
     * come last.
     */
    public fun developing(): Colour = Colour(Native.developing(text))

    override fun equals(other: Any?): Boolean = other is Colour && text == other.text

    override fun hashCode(): Int = text.hashCode()

    override fun toString(): String = text

    public companion object {
        /** That of the file. */
        public val PLAIN: Colour = Colour("{}")

        /** Reads a [text] such as [Colour.text]. What is no light and colour is [PLAIN]. */
        public fun of(text: String): Colour = Colour(Native.colour(text))

        /** What there is in [adjustments] beside exposure and white balance, which are right for one photo only. */
        public fun withoutExposure(adjustments: String): String = Native.withoutExposure(adjustments)
    }
}
