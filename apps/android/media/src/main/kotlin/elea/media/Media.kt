package elea.media

import java.io.InputStream

/** Where the phone's own camera app keeps its photos and videos. */
public const val CAMERA_FOLDER: String = "DCIM/Camera/"

public enum class MediaKind { PHOTO, VIDEO }

/** Where the media store keeps an item. The id is only unique on its volume and may be given anew after a reset. */
public data class MediaKey(
    val volume: String,
    val id: Long,
)

/** A photo or video as the media store lists it. */
public data class MediaItem(
    val key: MediaKey,
    val kind: MediaKind,
    /** The folder's path on its volume, such as `DCIM/Camera/`. */
    val folder: String,
    val name: String,
    val size: Long,
    val modifiedSeconds: Long,
    /** When it was taken as Android read it from the file; null when the file did not say. */
    val takenMillis: Long?,
    val addedSeconds: Long,
    /** The volume's generation at the last change, [NO_GENERATION] before Android 11. */
    val generation: Long,
    val mimeType: String? = null,
    /** In pixels as displayed; null when Android could not tell. */
    val width: Int? = null,
    val height: Int? = null,
    /** How long a video plays. */
    val durationMs: Long? = null,
) {
    /** When it was made; the last change is the best that is known without a date in the file. */
    val createdMillis: Long get() = takenMillis ?: (modifiedSeconds * 1000)
}

/** What only the file of an item says, read as the server reads it. */
public data class MediaFacts(
    /** The wall clock when it was taken, in milliseconds as if it were UTC; null when the file does not say. */
    val takenAt: Long?,
    /** The video inside a motion photo. */
    val clip: Clip? = null,
)

/** What a photo says of the camera and of where it was taken. */
public data class PhotoDetails(
    val make: String?,
    val model: String?,
    val lens: String?,
    val latitude: Double?,
    val longitude: Double?,
)

public const val NO_GENERATION: Long = 0L

/** A volume of the phone: its own storage or a memory card. */
public data class Volume(
    val name: String,
    /** Changes when the media store may have given its ids anew. */
    val version: String,
    /** Grows with every change on the volume; null before Android 11. */
    val generation: Long?,
)

/** A folder with photos or videos, the same path on every volume taken together. */
public data class Folder(
    val path: String,
    val photos: Int,
    val videos: Int,
)

/** How much of one kind of media the user lets the app see. */
public enum class Access { NONE, SELECTED, ALL }

public data class MediaAccess(
    val photos: Access,
    val videos: Access,
    /** Without it Android hands out files with their position blanked, and says nothing. */
    val locations: Boolean,
) {
    val any: Boolean get() = photos != Access.NONE || videos != Access.NONE
    val all: Boolean get() = photos == Access.ALL && videos == Access.ALL
}

/** The phone's media store. Items still being written and items in the trash are not in it. */
public interface MediaIndex {
    public fun access(): MediaAccess

    /** The volumes that are mounted now. */
    public fun volumes(): List<Volume>

    /** The items in [folders], or only those that changed after the generation [after]. */
    public fun items(
        volume: Volume,
        folders: Set<String>,
        after: Long? = null,
    ): List<MediaItem>

    /** The ids of all items in [folders]. */
    public fun ids(
        volume: Volume,
        folders: Set<String>,
    ): Set<Long>

    /** What the phone's own gallery marks as a favourite on [volume], which it can from Android 11 on. */
    public fun favourites(volume: Volume): Set<MediaKey>

    public fun folders(): List<Folder>

    /**
     * The file's bytes: the unchanged original, or with [locations] false the copy Android blanks the position in.
     * Throws an [java.io.IOException] when the file is gone.
     */
    public fun open(
        key: MediaKey,
        kind: MediaKind,
        locations: Boolean,
    ): InputStream

    /** What the item's file itself says; throws an [java.io.IOException] when it cannot be read. */
    public fun facts(
        key: MediaKey,
        kind: MediaKind,
        locations: Boolean,
    ): MediaFacts
}
