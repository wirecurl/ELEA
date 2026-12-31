package elea.engine

import elea.core.Place
import elea.core.TintRange

/** What comes of picking something in a photo. */
public sealed interface Picked<out T>

public data class Chosen<T>(
    val what: T,
) : Picked<T>

/** Why nothing does. */
public enum class Unpicked : Picked<Nothing> {
    // In the order of the numbers that Rust has for these.
    TOO_BRIGHT,
    TOO_DARK,
    TOO_COLOURFUL,

    /** There is not enough memory for what goes by it. */
    TOO_LARGE,
}

/** White balance. */
public data class Balance(
    val temperature: Double,
    val tint: Double,
)

/** The pixels that count for a [place] in a photo, or a picture of all of it, of this size; null beside it. */
public fun patchAround(
    place: Place,
    width: Int,
    height: Int,
): Part? {
    val sides = Native.patch(place.x, place.y, width, height)
    if (sides.isEmpty()) return null
    val (left, top, right, bottom) = sides
    return Part(left, top, right, bottom)
}

/**
 * What makes the [pixels] at a [part] of a photo grey, which are in RGBA with 8 bits each in this [space], where light and
 * colour start from this [base].
 */
public fun whiteOf(
    pixels: ByteArray,
    part: Part,
    space: Space,
    base: Base = Base.PICTURE,
): Picked<Balance> =
    Native.white(pixels, part.width, part.height, space.isDisplayP3, base.isLight).picked { (temperature, tint) ->
        Balance(temperature, tint)
    }

/**
 * The colours around that of what the [pixels] at a [part] of a photo show, for a mask. They are in RGBA with 8 bits each
 * in this [space].
 */
public fun tintOf(
    pixels: ByteArray,
    part: Part,
    space: Space,
): Picked<TintRange> =
    Native.tint(pixels, part.width, part.height, space.isDisplayP3).picked { (red, yellow, tolerance) ->
        TintRange(red, yellow, tolerance)
    }

private inline fun <T> DoubleArray.picked(what: (DoubleArray) -> T): Picked<T> =
    if (size == 1) Unpicked.entries[this[0].toInt()] else Chosen(what(this))

/** A range that changes a colour, and how far it goes along with the one that does so the most: up to 1. */
public data class AimedRange(
    val range: ColourRange,
    val share: Double,
)

/**
 * The ranges that change what the [pixels] at a [part] of a photo show under this [colour], from the one that does so the
 * most; none for a grey. The pixels are in RGBA with 8 bits each in this [space].
 */
public fun rangesOf(
    pixels: ByteArray,
    part: Part,
    space: Space,
    colour: Colour,
): List<AimedRange> =
    Native
        .aim(pixels, part.width, part.height, space.isDisplayP3, colour.text)
        .asList()
        .chunked(2) { (range, share) -> AimedRange(ColourRange.entries[range.toInt()], share) }
