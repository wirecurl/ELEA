package elea.core

import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.decodeFromJsonElement

/** The most spots of a photo, and the most pieces all of them have together. */
public const val MOST_SPOTS: Int = 100
public const val MOST_PIECES: Int = 200

/**
 * A stroke over something that is to go, which shows other parts of the photo instead, as in the protocol crate
 * (`retouch.rs`). Its lengths are parts of the longer side of the photo.
 */
@Serializable
public data class RetouchSpot(
    val radius: Double,
    /** Whether it shows its patches as they are, not fitted to what is around it. */
    val copies: Boolean = false,
    val pieces: List<RetouchPiece>,
) {
    public companion object {
        private val RADII = 0.002..0.05

        /** The spots in the JSON of an edit; null when there is something about them that this app does not know. */
        public fun allKnown(spots: JsonElement): List<RetouchSpot>? =
            try {
                Json.decodeFromJsonElement<List<RetouchSpot>>(spots).takeIf { all ->
                    all.size <= MOST_SPOTS && all.sumOf { it.pieces.size } <= MOST_PIECES &&
                        all.all { it.radius in RADII && it.pieces.isNotEmpty() }
                }
            } catch (_: SerializationException) {
                null
            }
    }
}

/** A part of the stroke of a spot. */
@Serializable
public data class RetouchPiece(
    val points: List<Place>,
    /** The way from here to its patch. */
    val from: Place,
)
