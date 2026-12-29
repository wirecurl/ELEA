package elea.engine

import elea.core.Place

/** What white balance makes of something in a photo that should be grey. */
public sealed interface White

/** It is grey with these. */
public data class Balance(
    val temperature: Double,
    val tint: Double,
) : White

/** Why nothing makes it so, in the order of the numbers that Rust has for them. */
public enum class Unpicked : White {
    TOO_BRIGHT,
    TOO_DARK,
    TOO_COLOURFUL,
}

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

/** What makes the [pixels] at a [part] of a photo grey, which are in RGBA with 8 bits each in this [space]. */
public fun whiteOf(
    pixels: ByteArray,
    part: Part,
    space: Space,
): White {
    val numbers = Native.white(pixels, part.width, part.height, space.isDisplayP3)
    return if (numbers.size == 1) Unpicked.entries[numbers[0].toInt()] else Balance(numbers[0], numbers[1])
}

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
