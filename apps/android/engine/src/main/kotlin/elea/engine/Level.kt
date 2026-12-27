package elea.engine

import elea.core.Perspective

/** How a photo has to be turned and tilted for what is upright in it to stand upright, as the lines in it tell. */
public data class Level(
    /** Clockwise in degrees. */
    val straighten: Double,
    /** As the mirrored and turned photo has it. */
    val tilt: Perspective,
) {
    public companion object {
        /** That of a [photo] once it is [mirrored] and turned; null when nothing in it tells. Takes a moment. */
        public fun of(
            photo: Pixels,
            mirrored: Boolean,
            quarterTurns: Int,
        ): Level? {
            val numbers = Native.level(photo.bytes, photo.width, photo.height, mirrored, quarterTurns)
            if (numbers.isEmpty()) return null
            val (straighten, vertical, horizontal) = numbers
            return Level(straighten, Perspective(vertical, horizontal))
        }
    }
}
