package elea.engine

/** Takes noise out of a picture and sharpens it, which comes before its light and colour. */
public class Refining private constructor(
    private val number: Long,
    private val width: Int,
    private val height: Int,
) : AutoCloseable {
    /** What of the picture it has to be told to draw this [part]: some more around it. */
    public fun needs(part: Part): Part {
        val (left, top, right, bottom) = part
        val needs = Native.refiningNeeds(number, width, height, left, top, right, bottom)
        return Part(needs[0], needs[1], needs[2], needs[3])
    }

    /**
     * This [part] of the picture from the [pixels] of what that [needs]; the array may be longer. All are in RGBA with 8
     * bits each. It takes a while and, beside the arrays, up to 70 MB, however large the part is.
     */
    public fun draw(
        part: Part,
        pixels: ByteArray,
    ): ByteArray {
        val (left, top, right, bottom) = part
        return Native.refine(number, pixels, width, height, left, top, right, bottom)
    }

    override fun close(): Unit = Native.closeRefining(number)

    public companion object {
        /**
         * What [adjustments], in the JSON of the server, do to a picture of [width] by [height] pixels that is [scale] times
         * as large as its file; null when they do nothing of this kind.
         */
        public fun of(
            adjustments: String,
            width: Int,
            height: Int,
            scale: Double,
        ): Refining? = Native.refining(adjustments, scale).takeIf { it != 0L }?.let { Refining(it, width, height) }
    }
}
