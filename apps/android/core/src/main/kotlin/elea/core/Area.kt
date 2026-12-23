package elea.core

import kotlinx.serialization.Serializable

/** A part of a picture, in fractions of its width and height. */
@Serializable
public data class Area(
    val left: Double,
    val top: Double,
    val width: Double,
    val height: Double,
) {
    /** What the two share of all they cover together. */
    public fun overlap(other: Area): Double {
        val across = minOf(left + width, other.left + other.width) - maxOf(left, other.left)
        val down = minOf(top + height, other.top + other.height) - maxOf(top, other.top)
        val shared = maxOf(across, 0.0) * maxOf(down, 0.0)
        val covered = width * height + other.width * other.height - shared
        return if (covered > 0) shared / covered else 0.0
    }

    public companion object {
        public val WHOLE: Area = Area(0.0, 0.0, 1.0, 1.0)
    }
}
