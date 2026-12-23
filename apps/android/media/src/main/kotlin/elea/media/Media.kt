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
    val createdMillis: Long,
    val addedSeconds: Long,
    /** The volume's generation at the last change, [NO_GENERATION] before Android 11. */
    val generation: Long,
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
}
