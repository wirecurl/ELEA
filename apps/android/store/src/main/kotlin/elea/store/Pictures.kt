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

/** What the server shows of the asset with this [key], which may not be its edit yet; null without such an asset. */
internal fun wantedOfShown(
    connection: SQLiteConnection,
    key: Long,
    rendition: Rendition,
): WantedFile? {
    val (id, thumbhash) =
        connection
            .query(
                """
                SELECT id, iif(r.asset_id IS NULL, a.thumbhash, r.thumbhash)
                FROM assets a LEFT JOIN redrawn r ON r.asset_id = a.id WHERE key = ?
                """,
                key,
            ) { it.getText(0) to if (it.isNull(1)) ByteArray(0) else it.getBlob(1) }
            .firstOrNull() ?: return null
    if (rendition != Rendition.ORIGINAL) {
        return WantedFile("api/assets/$id/${rendition.path}", rendition, id, versionOf(thumbhash))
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
    val sql = "SELECT id FROM assets JOIN edits ON asset_id = id WHERE key = ? AND rendering_id IS NOT NULL"
    val id =
        connection.query(sql, key) { it.getText(0) }.firstOrNull() ?: return wantedOfShown(connection, key, rendition)
    val file = readAsset(connection, key)?.file?.id ?: return null
    return WantedFile("api/assets/$id/${rendition.path}", rendition, file, version = 0, mapOf("unedited" to "true"))
}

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
) {
    /** What it can be drawn from for a [rendition], the best first: a small picture has too little left once it is cut. */
    fun sourcesFor(rendition: Rendition): List<Rendition> {
        val isWhole = redrawn.edit.straighten == 0.0 && redrawn.edit.crop == Area.WHOLE
        return if (rendition == Rendition.THUMBNAIL && isWhole) {
            listOf(Rendition.THUMBNAIL, Rendition.PREVIEW)
        } else {
            listOf(Rendition.PREVIEW)
        }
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
