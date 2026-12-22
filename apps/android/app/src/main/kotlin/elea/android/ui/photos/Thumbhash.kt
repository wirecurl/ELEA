package elea.android.ui.photos

import kotlin.math.PI
import kotlin.math.cos
import kotlin.math.max
import kotlin.math.roundToInt

/** Pixels as ARGB, row by row. */
internal class Pixels(
    val width: Int,
    val height: Int,
    val argb: IntArray,
)

/** The longer side of a decoded placeholder. A thumbhash holds seven waves at most, which this many pixels can show. */
private const val SIDE = 16

private const val HEADER = 5

/** Where the image begins behind the header, which transparency makes a byte longer. */
private fun waveStart(hash: ByteArray) = if (hasAlpha(hash)) HEADER + 1 else HEADER

private fun hasAlpha(hash: ByteArray) = hash[2].toInt() and 0x80 != 0

/** The colour an image has on average, as ARGB; null for what is no thumbhash. */
internal fun thumbhashColour(hash: ByteArray): Int? {
    if (hash.size < HEADER) return null
    val header = header(hash)
    return colour(luminance(header), warmth(header, 6), warmth(header, 12))
}

private fun header(hash: ByteArray) = byte(hash, 0) or (byte(hash, 1) shl 8) or (byte(hash, 2) shl 16)

private fun byte(
    hash: ByteArray,
    index: Int,
) = hash[index].toInt() and 0xFF

private fun luminance(header: Int) = (header and 63) / 63f

private fun warmth(
    header: Int,
    shift: Int,
) = ((header shr shift) and 63) / 31.5f - 1

private fun colour(
    l: Float,
    p: Float,
    q: Float,
): Int {
    val b = l - 2f / 3 * p
    val r = (3 * l - b + q) / 2
    val g = r - q
    return (0xFF shl 24) or (channel(r) shl 16) or (channel(g) shl 8) or channel(b)
}

private fun channel(value: Float) = (value.coerceIn(0f, 1f) * 255).roundToInt()

/** The blurred image a thumbhash describes, without its transparency; null for what is no thumbhash. */
internal fun decodeThumbhash(hash: ByteArray): Pixels? {
    if (hash.size < HEADER) return null
    val header = header(hash)
    val scales = byte(hash, 3) or (byte(hash, 4) shl 8)
    val long = if (hasAlpha(hash)) 5 else 7
    val short = scales and 7
    val landscape = scales and 0x8000 != 0
    if (short == 0) return null
    val waves = Waves(hash)
    val l =
        waves
            .read(
                max(3, if (landscape) long else short),
                max(3, if (landscape) short else long),
                ((header shr 18) and 31) / 31f,
            )
    // A quarter more, since rounding took some of the colour.
    val p = waves.read(3, 3, ((scales shr 3) and 63) / 63f * 1.25f)
    val q = waves.read(3, 3, ((scales shr 9) and 63) / 63f * 1.25f)
    if (l == null || p == null || q == null) return null

    val ratio = if (landscape) long / short.toFloat() else short / long.toFloat()
    val width = if (ratio > 1) SIDE else (SIDE * ratio).roundToInt()
    val height = if (ratio > 1) (SIDE / ratio).roundToInt() else SIDE
    val across = cosines(width)
    val down = cosines(height)
    val argb = IntArray(width * height)
    val lRow = FloatArray(MAX_WAVES)
    val pRow = FloatArray(MAX_WAVES)
    val qRow = FloatArray(MAX_WAVES)
    for (y in 0 until height) {
        l.rowInto(lRow, down, y)
        p.rowInto(pRow, down, y)
        q.rowInto(qRow, down, y)
        for (x in 0 until width) {
            argb[y * width + x] =
                colour(
                    luminance(header) + sum(lRow, l.across, across, x),
                    warmth(header, 6) + sum(pRow, p.across, across, x),
                    warmth(header, 12) + sum(qRow, q.across, across, x),
                )
        }
    }
    return Pixels(width, height, argb)
}

private const val MAX_WAVES = 7

/** For each pixel of a side, the value of each wave there. */
private fun cosines(size: Int) =
    FloatArray(size * MAX_WAVES) { at -> cos(PI / size * (at / MAX_WAVES + 0.5) * (at % MAX_WAVES)).toFloat() }

private fun sum(
    row: FloatArray,
    waves: Int,
    across: FloatArray,
    x: Int,
): Float {
    var sum = 0f
    for (wave in 0 until waves) sum += row[wave] * across[x * MAX_WAVES + wave]
    return sum
}

/** Reads the strengths of the waves, packed as four bits each, one channel after the other. */
private class Waves(
    private val hash: ByteArray,
) {
    private var at = waveStart(hash) * 2

    fun read(
        across: Int,
        down: Int,
        scale: Float,
    ): Channel? {
        val strengths = FloatArray(across * down)
        for (cy in 0 until down) {
            var cx = if (cy == 0) 1 else 0
            while (cx * down < across * (down - cy)) {
                if (at / 2 >= hash.size) return null
                val nibble = (byte(hash, at / 2) shr (at % 2 * 4)) and 15
                strengths[cy * across + cx] = (nibble / 7.5f - 1) * scale
                at += 1
                cx += 1
            }
        }
        return Channel(across, down, strengths)
    }
}

private class Channel(
    val across: Int,
    private val down: Int,
    private val strengths: FloatArray,
) {
    /** Adds up the waves down the image at row [y], which leaves those across it. */
    fun rowInto(
        row: FloatArray,
        cosines: FloatArray,
        y: Int,
    ) {
        for (cx in 0 until across) {
            var sum = 0f
            for (cy in 0 until down) sum += strengths[cy * across + cx] * cosines[y * MAX_WAVES + cy]
            row[cx] = 2 * sum
        }
    }
}
