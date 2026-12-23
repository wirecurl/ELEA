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
    /** Nothing was found, and the user deleted a file with these bytes for good. */
    val deleted: Boolean = false,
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

/** How far the backup is, for the user to see with the device in the web app. */
@Serializable
internal data class BackupReport(
    val waiting: Int,
    /** What the server refused. */
    val failed: Int,
    /** What is deleted for good on the server. */
    val leftOut: Int,
)

@Serializable
internal data class BackupReported(
    /** When the user last asked to have files they deleted for good backed up again. */
    val deletedFilesForgottenAt: String? = null,
)

@Serializable
internal data class Uploaded(
    val assetId: String,
)

@Serializable
internal data class AssetMove(
    val target: String,
    val assetIds: List<String>,
)

/** A change the server applies once for its [id], a UUIDv7. */
@Serializable
internal data class CommandRequest(
    val id: String,
    val command: AlbumCommand,
)

@Serializable
internal sealed interface AlbumCommand {
    @Serializable
    @SerialName("createAlbum")
    data class Create(
        val albumId: String,
        val name: String,
    ) : AlbumCommand

    @Serializable
    @SerialName("addToAlbum")
    data class Add(
        val albumId: String,
        val assetIds: List<String>,
    ) : AlbumCommand
}

@Serializable
internal data class CommandResult(
    val id: String,
)

/** What the server learns about a file besides its bytes. */
internal data class FileFacts(
    val role: Role,
    val localId: String,
    val name: String,
    val createdMillis: Long,
    /** Null leaves it to the server, which looks for a camera in the file's metadata. */
    val cameraPhoto: Boolean?,
    /** `personal` or `shared` where the user chose; null leaves it to the contribution rules. */
    val library: String? = null,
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
