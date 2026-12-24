package elea.engine

/** A number of light and colour, in the order of `crates/android`: exposure in stops, the others in percent. */
public enum class Setting(
    public val range: ClosedFloatingPointRange<Double> = -100.0..100.0,
    public val step: Double = 1.0,
) {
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
}

/**
 * Light and colour of a photo and the style in them, with all that a later version wrote among them. Two are equal when
 * they are saved as the same.
 */
public class Colour private constructor(
    /** JSON with `adjustments` and `style` as the server has them, either left out when there is none. */
    public val text: String,
) {
    private val amounts by lazy(LazyThreadSafetyMode.NONE) { Native.amounts(text) }

    /** The part of it that is drawn. */
    public val adjustments: String by lazy { Native.adjustments(text) }

    /** The value of a [setting], 0 when it changes nothing. */
    public operator fun get(setting: Setting): Double = amounts[setting.ordinal]

    /** With another [value] of a [setting]. The style stays as strong as it is. */
    public fun with(
        setting: Setting,
        value: Double,
    ): Colour = Colour(Native.withAmount(text, setting.ordinal, value))

    override fun equals(other: Any?): Boolean = other is Colour && text == other.text

    override fun hashCode(): Int = text.hashCode()

    override fun toString(): String = text

    public companion object {
        /** That of the file. */
        public val PLAIN: Colour = Colour("{}")

        /** Reads a [text] such as [Colour.text]. What is no light and colour is [PLAIN]. */
        public fun of(text: String): Colour = Colour(Native.colour(text))
    }
}
