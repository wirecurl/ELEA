package elea.core

import kotlinx.serialization.Serializable

/** From where to where a video is shown, in milliseconds of the whole. */
@Serializable
public data class VideoTrim(
    val startMs: Long,
    val endMs: Long,
) {
    public val lengthMs: Long get() = endMs - startMs

    /** Whether it leaves at least a second of a video of this length, or all of a shorter one. */
    public fun isValidFor(wholeMs: Long): Boolean =
        startMs >= 0 && endMs <= wholeMs && lengthMs >= leastOf(wholeMs).coerceAtLeast(1)

    /** Whether it leaves the whole of a video of this length. */
    public fun isWhole(wholeMs: Long): Boolean = startMs == 0L && endMs >= wholeMs

    /** The part with another start, as near to [atMs] as its end allows. */
    public fun startingAt(
        atMs: Long,
        wholeMs: Long,
    ): VideoTrim = copy(startMs = atMs.coerceIn(0, (endMs - leastOf(wholeMs)).coerceAtLeast(0)))

    /** The part with another end, as near to [atMs] as its start allows. */
    public fun endingAt(
        atMs: Long,
        wholeMs: Long,
    ): VideoTrim = copy(endMs = atMs.coerceIn((startMs + leastOf(wholeMs)).coerceAtMost(wholeMs), wholeMs))

    public companion object {
        /** The least the server leaves of a video, in milliseconds. */
        private const val LEAST = 1000L

        private fun leastOf(wholeMs: Long) = minOf(LEAST, wholeMs)

        public fun whole(ofMs: Long): VideoTrim = VideoTrim(0, ofMs)
    }
}
