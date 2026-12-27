package elea.engine

import elea.core.RetouchSpot

/** Whole pixels of a photo, up to but without [right] and [bottom]. */
public data class Part(
    val left: Int,
    val top: Int,
    val right: Int,
    val bottom: Int,
) {
    val width: Int get() = right - left
    val height: Int get() = bottom - top
}

/**
 * Draws the spots within a part of a photo, which it is first told the pixels of that it [needs]. All pixels are in RGBA
 * with 8 bits each.
 */
public class Retouching private constructor(
    private val number: Long,
) : AutoCloseable {
    /** Also some around the spots and wherever their patches come from. */
    public val needs: List<Part> = parts(Native.retouchingNeeds(number))

    /** The [pixels] of one of the parts it [needs]; the array may be longer. */
    public fun tell(
        part: Part,
        pixels: ByteArray,
    ): Unit = part.run { Native.tellRetouching(number, pixels, left, top, right, bottom) }

    /** Calls [lay] with each part that the spots change, all of them small, and its pixels. Takes a while. */
    public fun draw(lay: (Part, ByteArray) -> Unit): Unit =
        parts(Native.retouch(number)).forEachIndexed { index, part -> lay(part, Native.retouched(number, index)) }

    override fun close(): Unit = Native.closeRetouching(number)

    public companion object {
        /** Null when these cannot be the [spots] of a photo that is [width] by [height] pixels. */
        public fun of(
            spots: List<RetouchSpot>,
            width: Int,
            height: Int,
            within: Part = Part(0, 0, width, height),
        ): Retouching? {
            val (left, top, right, bottom) = within
            return Native
                .retouching(FORMAT.encodeToString(spots), width, height, left, top, right, bottom)
                .takeIf { it != 0L }
                ?.let(::Retouching)
        }

        private fun parts(numbers: IntArray) =
            numbers.toList().chunked(4) { (left, top, right, bottom) -> Part(left, top, right, bottom) }
    }
}
