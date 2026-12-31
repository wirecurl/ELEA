package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.Area

/** What to ask the server for, and the name to keep it under. */
internal class WantedFile(
    val path: String,
    val rendition: Rendition,
    val id: String,
    val version: Int,
    val query: Map<String, String> = emptyMap(),
    /** The key of what the user sees through an album alone, whose files go with it; null for what is their own. */
    val shared: Long? = null,
)

/** A [rendition] of the picture with this [key], which is seen through an album; null once it is not any more. */
internal fun wantedOfAlbum(
    connection: SQLiteConnection,
    key: Long,
    rendition: Rendition,
): WantedFile? {
    // The album may not give the original away, and who sees the picture alone needs no more than its preview.
    if (rendition == Rendition.ORIGINAL) return null
    val picture = albumPicture(connection, key) ?: return null
    val path = "${picture.path}/${rendition.path}"
    return WantedFile(path, rendition, picture.asset, versionOf(picture.thumbhash), shared = key)
}

private val UNEDITED = mapOf("unedited" to "true")

/** What the server shows of the asset with this [key], which may not be its edit yet; null without such an asset. */
internal fun wantedOfShown(
    connection: SQLiteConnection,
    key: Long,
    rendition: Rendition,
): WantedFile? {
    val (id, thumbhash, isEdited) =
        connection
            .query(
                """
                SELECT id, iif(r.asset_id IS NULL, a.thumbhash, r.thumbhash),
                    e.rendering_id IS NOT NULL OR EXISTS (SELECT 1 FROM trims t WHERE t.asset_id = a.id)
                FROM assets a LEFT JOIN redrawn r ON r.asset_id = a.id LEFT JOIN edits e ON e.asset_id = a.id
                WHERE key = ?
                """,
                key,
            ) { Triple(it.getText(0), if (it.isNull(1)) ByteArray(0) else it.getBlob(1), it.getLong(2) == 1L) }
            .firstOrNull() ?: return null
    if (rendition != Rendition.ORIGINAL) {
        // The server may have an edit by now that the phone has yet to hear of. Its picture must not pass for the file's.
        val query = if (isEdited) emptyMap() else UNEDITED
        return WantedFile("api/assets/$id/${rendition.path}", rendition, id, versionOf(thumbhash), query)
    }
    // An original never changes.
    val file = readAsset(connection, key)?.shown?.id ?: return null
    return WantedFile("api/assets/$id/resources/$file/${rendition.path}", rendition, file, version = 0)
}

/** A [rendition] of the file the photo with this [key] is made from, without its edit. */
internal fun wantedOfFile(
    connection: SQLiteConnection,
    key: Long,
    rendition: Rendition,
): WantedFile? {
    val (id, before) =
        connection
            .query(
                """
                SELECT id, untouched_file, untouched_thumbhash
                FROM assets JOIN edits ON asset_id = id WHERE key = ? AND rendering_id IS NOT NULL
                """,
                key,
            ) { it.getText(0) to if (it.isNull(1)) null else Untouched(it.getText(1), it.getBlob(2)) }
            .firstOrNull() ?: return wantedOfShown(connection, key, rendition)
    val file = readAsset(connection, key)?.file?.id ?: return null
    if (rendition == Rendition.ORIGINAL) {
        return WantedFile("api/assets/$id/resources/$file/${rendition.path}", rendition, file, version = 0)
    }
    // Under the name it had without the edit, so that what the phone loaded then is found.
    val (name, version) = if (before?.file == file) id to versionOf(before.thumbhash) else file to 0
    return WantedFile("api/assets/$id/${rendition.path}", rendition, name, version, UNEDITED)
}

/** Where the server has a photo without its edit in full size, the id of the [file] that is of, and its [version]. */
internal class WantedInFull(
    val path: String,
    /** Where it has the light on the sensor behind it. */
    val light: String,
    val file: String,
    val version: Int,
) {
    /** The server ignores it, but what is kept on the way must not pass for another file or version. */
    val query: Map<String, String> get() = mapOf("v" to "$file.${version.toHexString()}")
}

/** What to ask for to see all of the photo with this [key] without its edit. */
internal fun wantedInFull(
    connection: SQLiteConnection,
    key: Long,
): WantedInFull? {
    val asset = readAsset(connection, key)?.takeUnless { it.isVideo } ?: return null
    val id = connection.query("SELECT id FROM assets WHERE key = ?", key) { it.getText(0) }.firstOrNull() ?: return null
    // The server may develop a RAW anew, which its small pictures tell.
    val version = wantedOfFile(connection, key, Rendition.PREVIEW)?.version ?: return null
    return WantedInFull("api/assets/$id/unedited", "api/assets/$id/sensor-light", asset.file.id, version)
}

/** The [file] of a photo and the [thumbhash] of its picture. */
internal class Untouched(
    val file: String,
    val thumbhash: ByteArray,
)

/** What the server shows of the photo with this [id] as long as that is its file; null once it is an edit. */
internal fun readUntouched(
    connection: SQLiteConnection,
    id: String,
): Untouched? =
    connection
        .query(
            """
            SELECT a.key, a.display = 'raw', a.primary_resource_id, iif(r.asset_id IS NULL, a.thumbhash, r.thumbhash)
            FROM assets a LEFT JOIN redrawn r ON r.asset_id = a.id LEFT JOIN edits e ON e.asset_id = a.id
            WHERE a.id = ? AND e.rendering_id IS NULL
            """,
            id,
        ) { row ->
            val file =
                shownOf(
                    readResources(connection, row.getLong(0)),
                    isVideo = false,
                    row.getLong(1) == 1L,
                    row.getText(2),
                )
            if (file == null || row.isNull(3)) null else Untouched(file.id, row.getBlob(3))
        }.firstOrNull()

/**
 * A [rendition] of the photo with this [key] as it was taken; null when it shows as that. An edit made elsewhere before it
 * came here is a file beside the untouched one, which is no other rendition of the photo.
 */
internal fun wantedOfOriginal(
    connection: SQLiteConnection,
    key: Long,
    rendition: Rendition,
): WantedFile? {
    val asset = readAsset(connection, key) ?: return null
    val file = asset.original?.id ?: return null
    if (file == asset.file.id && rendition != Rendition.ORIGINAL) return wantedOfFile(connection, key, rendition)
    val id = connection.query("SELECT id FROM assets WHERE key = ?", key) { it.getText(0) }.firstOrNull() ?: return null
    return WantedFile("api/assets/$id/resources/$file/${rendition.path}", rendition, file, version = 0)
}

/** A picture the phone draws, and the name to keep it under. */
internal class Drawing(
    val id: String,
    val version: Int,
    val redrawn: Redrawn,
)

/** What it can be drawn from for a [rendition], the best first: a small picture has too little left once it is cut. */
internal fun Redrawn.sourcesFor(rendition: Rendition): List<Rendition> {
    val isWhole = edit.run { straighten == 0.0 && crop == Area.WHOLE && perspective.isNeutral }
    return if (rendition == Rendition.THUMBNAIL && isWhole) {
        listOf(Rendition.THUMBNAIL, Rendition.PREVIEW)
    } else {
        listOf(Rendition.PREVIEW)
    }
}

/** What the phone draws of the asset with this [key]; null when it shows what the server has. */
internal fun readDrawing(
    connection: SQLiteConnection,
    key: Long,
): Drawing? =
    connection
        .query("SELECT a.id, a.thumbhash FROM assets a JOIN redrawn r ON r.asset_id = a.id WHERE key = ?", key) {
            it.getText(0) to versionOf(it.getBlob(1))
        }.firstOrNull()
        ?.let { (id, version) -> readRedrawn(connection, id)?.let { Drawing(id, version, it) } }
