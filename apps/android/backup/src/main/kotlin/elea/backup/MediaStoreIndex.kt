package elea.backup

import android.Manifest.permission
import android.annotation.SuppressLint
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.database.Cursor
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import android.provider.MediaStore.Files.FileColumns
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream

/** Reads Android's media store. By itself it leaves out what is still being written and what is in the trash. */
internal class MediaStoreIndex(
    private val context: Context,
) : MediaIndex {
    private val resolver = context.contentResolver

    override fun access(): MediaAccess {
        val selected =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE &&
                granted(permission.READ_MEDIA_VISUAL_USER_SELECTED)
            ) {
                Access.SELECTED
            } else {
                Access.NONE
            }

        fun access(name: String) = if (granted(name)) Access.ALL else selected
        val (photos, videos) =
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                access(permission.READ_MEDIA_IMAGES) to access(permission.READ_MEDIA_VIDEO)
            } else {
                access(permission.READ_EXTERNAL_STORAGE).let { it to it }
            }
        return MediaAccess(photos, videos, granted(permission.ACCESS_MEDIA_LOCATION))
    }

    private fun granted(name: String) = context.checkSelfPermission(name) == PackageManager.PERMISSION_GRANTED

    override fun volumes(): List<Volume> =
        MediaStore.getExternalVolumeNames(context).mapNotNull { name ->
            try {
                Volume(
                    name,
                    MediaStore.getVersion(context, name),
                    if (generations) MediaStore.getGeneration(context, name) else null,
                )
            } catch (_: IllegalArgumentException) {
                // The memory card was taken out since its name was read.
                null
            }
        }

    @SuppressLint("InlinedApi") // Its use depends on `generations`.
    override fun items(
        volume: Volume,
        folders: Set<String>,
        after: Long?,
    ): List<MediaItem> {
        val columns =
            listOfNotNull(
                FileColumns._ID,
                FileColumns.MEDIA_TYPE,
                FileColumns.RELATIVE_PATH,
                FileColumns.DISPLAY_NAME,
                FileColumns.SIZE,
                FileColumns.DATE_MODIFIED,
                FileColumns.DATE_ADDED,
                FileColumns.DATE_TAKEN,
                FileColumns.GENERATION_MODIFIED.takeIf { generations },
            )
        val changed = if (after == null) null else "${FileColumns.GENERATION_MODIFIED} > $after"
        return query(volume, folders, columns, changed) {
            val modified = it.getLong(5)
            MediaItem(
                key = MediaKey(volume.name, it.getLong(0)),
                kind = kind(it.getInt(1)),
                folder = it.getString(2),
                name = it.getString(3) ?: "",
                size = it.getLong(4),
                modifiedSeconds = modified,
                // Android takes it from the file's metadata; without one, the last change is the best that is known.
                createdMillis = if (it.isNull(7)) modified * MILLIS else it.getLong(7),
                addedSeconds = it.getLong(6),
                generation = if (generations) it.getLong(8) else NO_GENERATION,
            )
        }
    }

    override fun ids(
        volume: Volume,
        folders: Set<String>,
    ): Set<Long> = query(volume, folders, listOf(FileColumns._ID)) { it.getLong(0) }.toSet()

    override fun folders(): List<Folder> =
        volumes()
            .flatMap { volume ->
                query(volume, null, listOf(FileColumns.RELATIVE_PATH, FileColumns.MEDIA_TYPE)) {
                    it.getString(0) to kind(it.getInt(1))
                }
            }.groupBy({ it.first }, { it.second })
            .map { (path, kinds) ->
                val photos = kinds.count { it == MediaKind.PHOTO }
                Folder(path, photos, kinds.size - photos)
            }

    private fun <T> query(
        volume: Volume,
        folders: Set<String>?,
        columns: List<String>,
        condition: String? = null,
        read: (Cursor) -> T,
    ): List<T> {
        val conditions =
            listOfNotNull(
                "${FileColumns.MEDIA_TYPE} IN (${FileColumns.MEDIA_TYPE_IMAGE}, ${FileColumns.MEDIA_TYPE_VIDEO})",
                if (folders == null) {
                    "${FileColumns.RELATIVE_PATH} IS NOT NULL"
                } else {
                    "${FileColumns.RELATIVE_PATH} IN (${folders.joinToString { "?" }})"
                },
                condition,
            )
        val cursor =
            try {
                resolver.query(
                    MediaStore.Files.getContentUri(volume.name),
                    columns.toTypedArray(),
                    conditions.joinToString(" AND "),
                    folders?.toTypedArray(),
                    null,
                )
            } catch (_: IllegalArgumentException) {
                // The memory card was taken out since its name was read.
                null
            }
        return cursor?.use { buildList { while (it.moveToNext()) add(read(it)) } }.orEmpty()
    }

    override fun open(
        key: MediaKey,
        kind: MediaKind,
        locations: Boolean,
    ): InputStream {
        val collection =
            when (kind) {
                MediaKind.PHOTO -> MediaStore.Images.Media.getContentUri(key.volume)
                MediaKind.VIDEO -> MediaStore.Video.Media.getContentUri(key.volume)
            }
        val uri = ContentUris.withAppendedId(collection, key.id)
        return try {
            openOriginal(if (locations) MediaStore.setRequireOriginal(uri) else uri)
        } catch (e: SecurityException) {
            throw IOException("not allowed to read the file", e)
        } catch (e: UnsupportedOperationException) {
            throw IOException("not allowed to read the file with its position", e)
        } ?: throw FileNotFoundException()
    }

    private fun openOriginal(uri: Uri): InputStream? {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) return resolver.openInputStream(uri)
        // From Android 12 on, apps that do not say they play HEVC may get videos converted.
        val unconverted = Bundle().apply { putBoolean(MediaStore.EXTRA_ACCEPT_ORIGINAL_MEDIA_FORMAT, true) }
        return resolver.openTypedAssetFileDescriptor(uri, "*/*", unconverted)?.createInputStream()
    }

    private companion object {
        const val MILLIS = 1000
        val generations = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R

        fun kind(mediaType: Int) = if (mediaType == FileColumns.MEDIA_TYPE_VIDEO) MediaKind.VIDEO else MediaKind.PHOTO
    }
}
