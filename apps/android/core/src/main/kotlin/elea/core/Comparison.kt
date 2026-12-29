package elea.core

import kotlinx.serialization.Serializable
import kotlin.math.ceil
import kotlin.math.floor

/** The photos of a comparison and what was done with them so far, which changes nothing in the library. */
@Serializable
public data class Comparison(
    /** All of them, in the order they are numbered. */
    val keys: List<Long>,
    /** Those taken out, the last one last. */
    val out: List<Long> = emptyList(),
    /** The photo that has the focus, unless it is gone. */
    private val focus: Long? = keys.firstOrNull(),
    /** Its place among those shown, which counts once it is gone. */
    private val place: Int = 0,
    /** The first photo on the screen, where there is not room for all. */
    private val first: Int = 0,
) {
    /** The photos that are compared: neither taken out nor [gone] from the library meanwhile. */
    public fun shown(gone: Set<Long> = emptySet()): List<Long> = keys.filter { it !in out && it !in gone }

    /** The one with the focus among those [shown]; null without any. */
    public fun focused(shown: List<Long>): Long? = shown.getOrNull(focusIn(shown))

    private fun focusIn(shown: List<Long>): Int =
        shown.indexOf(focus).let { if (it < 0) minOf(place, shown.lastIndex) else it }

    /** The first of those [shown] on a screen with [room] for so many. */
    public fun firstOf(
        shown: List<Long>,
        room: Int,
    ): Int = first.coerceIn(0, maxOf(0, shown.size - room))

    /** Those [shown] on a screen with [room] for so many. */
    public fun onScreen(
        shown: List<Long>,
        room: Int,
    ): List<Long> = shown.drop(firstOf(shown, room)).take(room)

    /** Gives one of those [shown] the focus and brings it on the screen. */
    public fun focusOn(
        shown: List<Long>,
        key: Long,
        room: Int,
    ): Comparison {
        val index = shown.indexOf(key)
        if (index < 0) return this
        val start = firstOf(shown, room)
        return copy(focus = key, place = index, first = maxOf(minOf(start, index), index - room + 1))
    }

    /** Goes [by] so many screens on or, if less than none, back. The last photos fill theirs. */
    public fun turned(
        shown: List<Long>,
        by: Int,
        room: Int,
    ): Comparison {
        val start = firstOf(shown, room)
        val next = (start + by * room).coerceIn(0, maxOf(0, shown.size - room))
        return if (next == start) this else copy(first = next).focusOn(shown, shown[next], room)
    }

    /** Takes one of those [shown] out; the last one stays. The next one takes its place and the focus it had. */
    public fun without(
        shown: List<Long>,
        key: Long,
    ): Comparison {
        val index = shown.indexOf(key)
        if (index < 0 || shown.size == 1) return this
        val left = shown - key
        val next = focused(shown).takeIf { it != key } ?: left[minOf(index, left.lastIndex)]
        return copy(out = out + key, focus = next, place = left.indexOf(next))
    }

    /** Puts one that was taken out back to where it was, with the focus, unless it is [gone]. */
    public fun with(
        key: Long,
        gone: Set<Long>,
        room: Int,
    ): Comparison {
        if (key !in out || key in gone) return this
        val back = copy(out = out - key)
        return back.focusOn(back.shown(gone), key, room)
    }

    /** Goes on with photos that have other keys now, as when the server got a file of the phone. */
    public fun renamed(names: Map<Long, Long>): Comparison {
        fun nameOf(key: Long) = names[key] ?: key
        return copy(
            keys = keys.map(::nameOf).distinct(),
            out = out.map(::nameOf).distinct(),
            focus = focus?.let(::nameOf),
        )
    }

    public companion object {
        /** How many photos are compared at once. */
        public const val LEAST: Int = 2
        public const val MOST: Int = 12

        /** Begins with the focus on the photo [from], or else on the first. */
        public fun of(
            keys: List<Long>,
            from: Long? = null,
        ): Comparison {
            val index = maxOf(0, keys.indexOf(from))
            return Comparison(keys, focus = keys.getOrNull(index), place = index, first = index)
        }
    }
}

/** Panes of one size for photos, so many in a row. */
public data class Arrangement(
    val columns: Int,
    val width: Int,
    val height: Int,
) {
    private fun shows(aspect: Float): Double {
        if (width <= 0 || height <= 0 || !(aspect > 0)) return 0.0
        val wide = minOf(width.toDouble(), height * aspect.toDouble())
        return wide * wide / aspect
    }

    public companion object {
        /** As many in a row as shows photos of these [aspects] largest in a room, [gap] apart. */
        public fun of(
            width: Int,
            height: Int,
            aspects: List<Float>,
            gap: Int,
        ): Arrangement =
            (1..maxOf(1, aspects.size))
                .map { columns ->
                    val rows = ceil(aspects.size.coerceAtLeast(1) / columns.toDouble()).toInt()

                    fun part(
                        length: Int,
                        parts: Int,
                    ) = maxOf(0, floor((length - gap * (parts - 1)) / parts.toDouble()).toInt())
                    Arrangement(columns, part(width, columns), part(height, rows))
                }.maxBy { arrangement -> aspects.sumOf(arrangement::shows) }
    }
}
