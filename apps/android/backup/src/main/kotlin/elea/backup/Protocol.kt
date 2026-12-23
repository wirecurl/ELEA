package elea.backup

import elea.media.CAMERA_FOLDER
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable

/** What a file is to its asset; see `docs/uploads.md`. */
@Serializable
internal enum class Role(
    val header: String,
) {
    @SerialName("photo")
    PHOTO("photo"),

    @SerialName("video")
    VIDEO("video"),

    @SerialName("fullSizePhoto")
    EDITED_PHOTO("fullSizePhoto"),

    @SerialName("fullSizeVideo")
    EDITED_VIDEO("fullSizeVideo"),
}

@Serializable
internal data class UploadCheck(
    val items: List<UploadCheckItem>,
)

@Serializable
internal data class UploadCheckItem(
    val localId: String,
    val role: Role,
    val sha256: String,
)

@Serializable
internal data class UploadChecked(
    val items: List<UploadCheckResult>,
)

@Serializable
internal data class UploadCheckResult(
    val found: Found? = null,
)

@Serializable
internal enum class Found {
    /** The server has a file of this role under the local id, whatever its bytes. */
    @SerialName("key")
    KEY,

    /** The server has these bytes. */
    @SerialName("sha256")
    BYTES,
}

@Serializable
internal data class Uploaded(
    val assetId: String,
)

/** What the server learns about a file besides its bytes. */
internal data class FileFacts(
    val role: Role,
    val localId: String,
    val name: String,
    val createdMillis: Long,
    /** Null leaves it to the server, which looks for a camera in the file's metadata. */
    val cameraPhoto: Boolean?,
)

/** `DCIM/` also takes screenshots and what other apps and real cameras bring; only the clear cases are stated. */
internal fun cameraPhoto(folder: String): Boolean? =
    when {
        folder == CAMERA_FOLDER -> true
        folder.contains("Screenshots", ignoreCase = true) -> false
        else -> null
    }

/** UTF-8 percent-encoded, with only the characters left that every header may carry unescaped. */
internal fun percentEncoded(text: String): String =
    buildString {
        for (byte in text.encodeToByteArray()) {
            val char = byte.toInt().toChar()
            if (byte > 0 && (char.isLetterOrDigit() || char in "-._~")) {
                append(char)
            } else {
                append('%').append("%02X".format(byte))
            }
        }
    }
