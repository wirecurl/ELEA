package elea.core

import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.decodeFromJsonElement

/** What is done to a photo before all else: [spots] show another part of it, then the pupils of [eyes] get dark. */
@Serializable
public data class Retouch(
    val spots: List<RetouchSpot> = emptyList(),
    val eyes: List<RedEye> = emptyList(),
) {
    val isEmpty: Boolean get() = spots.isEmpty() && eyes.isEmpty()

    public companion object {
        public val NONE: Retouch = Retouch()
    }
}

/** The most eyes of a photo. */
public const val MOST_EYES: Int = 100

/** A pupil that is red no more, as in the protocol crate (`eyes.rs`), in parts of the longer side of the photo. */
@Serializable
public data class RedEye(
    val at: Place,
    val radius: Double,
    /** What glows no more than this stays as it is. */
    val least: Double,
) {
    public companion object {
        private val RADII = 0.0002..0.05
        private val LEAST = 0.1..20.0

        /** The eyes in the JSON of an edit; null when there is something about them that this app does not know. */
        public fun allKnown(eyes: JsonElement): List<RedEye>? =
            try {
                Json.decodeFromJsonElement<List<RedEye>>(eyes).takeIf { all ->
                    all.size <= MOST_EYES && all.all { it.radius in RADII && it.least in LEAST }
                }
            } catch (_: SerializationException) {
                null
            }
    }
}
