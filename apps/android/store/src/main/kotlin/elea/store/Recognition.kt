package elea.store

import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** Why there may be more to recognise than was found. */
@Serializable
public enum class RecognitionState {
    /** The smart search is switched off, which finds it. */
    @SerialName("off")
    OFF,

    /** The server does not have the model yet. */
    @SerialName("modelMissing")
    MODEL_MISSING,

    /** The server cannot recognise anything. */
    @SerialName("unavailable")
    UNAVAILABLE,

    @SerialName("working")
    WORKING,

    /** Every photo was looked at. */
    @SerialName("complete")
    COMPLETE,
}

/** How many photos were looked at, and why no more. */
@Serializable
public data class Looked(
    val state: RecognitionState,
    val photos: Photos,
) {
    @Serializable
    public data class Photos(
        val read: Int,
        val total: Int,
    )

    /** Whether more may be found among the photos nobody looked at. */
    public val isUnfinished: Boolean get() = photos.read < photos.total
}

/** How far the server is with recognising what photos show. */
@Serializable
public data class Recognition(
    /** With documents, receipts, handwriting and illustrations. */
    val contents: Looked,
    val qrCodes: Looked,
) {
    /** How far it is with a [collection]; null for one that goes by the files. */
    public fun of(collection: PhotoCollection): Looked? =
        when {
            collection == PhotoCollection.QR_CODES -> qrCodes
            collection.isRecognised -> contents
            else -> null
        }
}
