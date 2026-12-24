package elea.media

import android.Manifest.permission
import android.annotation.SuppressLint
import android.content.ContentResolver
import android.content.ContentUris
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.AssetFileDescriptor
import android.database.ContentObserver
import android.database.Cursor
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import android.provider.MediaStore.Files.FileColumns
import androidx.exifinterface.media.ExifInterface
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.transform
import kotlinx.coroutines.withContext
import java.io.FileInputStream
import java.io.FileNotFoundException
import java.io.IOException
import java.io.InputStream
import java.time.ZoneId
import kotlin.time.Duration.Companion.milliseconds

/** Reads Android's media store. By itself it leaves out what is still being written and what is in the trash. */
public class MediaStoreIndex(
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
                FileColumns.MIME_TYPE,
                FileColumns.WIDTH,
                FileColumns.HEIGHT,
                FileColumns.ORIENTATION,
                FileColumns.DURATION,
                FileColumns.GENERATION_MODIFIED.takeIf { generations },
            )
        val changed = if (after == null) null else "${FileColumns.GENERATION_MODIFIED} > $after"
        return query(volume, folders, columns, changed) {
            val sideways = it.getInt(11) % 180 != 0
            MediaItem(
                key = MediaKey(volume.name, it.getLong(0)),
                kind = kind(it.getInt(1)),
                folder = it.getString(2),
                name = it.getString(3) ?: "",
                size = it.getLong(4),
                modifiedSeconds = it.getLong(5),
                takenMillis = it.longOrNull(7),
                addedSeconds = it.getLong(6),
                generation = if (generations) it.getLong(13) else NO_GENERATION,
                mimeType = it.getString(8),
                width = it.sizeOrNull(if (sideways) 10 else 9),
                height = it.sizeOrNull(if (sideways) 9 else 10),
                durationMs = it.longOrNull(12),
            )
        }
    }

    override fun ids(
        volume: Volume,
        folders: Set<String>,
    ): Set<Long> = query(volume, folders, listOf(FileColumns._ID)) { it.getLong(0) }.toSet()

    @SuppressLint("InlinedApi") // Its use depends on `generations`.
    override fun favourites(volume: Volume): Set<MediaKey> =
        if (generations) {
            query(volume, null, listOf(FileColumns._ID), "${FileColumns.IS_FAVORITE} = 1") {
                MediaKey(volume.name, it.getLong(0))
            }.toSet()
        } else {
            emptySet()
        }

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
    ): InputStream = openFile(key, kind, locations).createInputStream()

    override fun facts(
        key: MediaKey,
        kind: MediaKind,
        locations: Boolean,
    ): MediaFacts =
        openFile(key, kind, locations).use { file ->
            when (kind) {
                MediaKind.PHOTO -> {
                    val exif = ExifInterface(file.fileDescriptor)
                    val xmp = exif.getAttributeBytes(ExifInterface.TAG_XMP)?.decodeToString()
                    MediaFacts(
                        takenAt(PhotoTags(exif::getAttribute, xmp)),
                        FileInputStream(file.fileDescriptor).channel.use { findClip(it, xmp) },
                    )
                }

                MediaKind.VIDEO -> {
                    val tags = FileInputStream(file.fileDescriptor).channel.use(::readVideoTags)
                    MediaFacts(tags?.let { takenAt(it, ZoneId.systemDefault()) })
                }
            }
        }

    /** What the photo [key] says of itself; null when it cannot be read. The position is only there if it may be. */
    public suspend fun details(key: MediaKey): PhotoDetails? =
        withContext(Dispatchers.IO) {
            try {
                openFile(key, MediaKind.PHOTO, access().locations).use { file ->
                    val exif = ExifInterface(file.fileDescriptor)
                    val position = exif.latLong
                    PhotoDetails(
                        make = exif.text(ExifInterface.TAG_MAKE),
                        model = exif.text(ExifInterface.TAG_MODEL),
                        lens = exif.text(ExifInterface.TAG_LENS_MODEL),
                        latitude = position?.get(0),
                        longitude = position?.get(1),
                    )
                }
            } catch (_: IOException) {
                null
            }
        }

    private fun ExifInterface.text(tag: String) = getAttribute(tag)?.trim()?.ifEmpty { null }

    private fun openFile(
        key: MediaKey,
        kind: MediaKind,
        locations: Boolean,
    ): AssetFileDescriptor {
        val uri = uriOf(key, kind)
        return try {
            resolver.openUnconverted(if (locations) MediaStore.setRequireOriginal(uri) else uri)
        } catch (e: SecurityException) {
            throw IOException("not allowed to read the file", e)
        } catch (e: UnsupportedOperationException) {
            throw IOException("not allowed to read the file with its position", e)
        }
    }

    private fun Cursor.longOrNull(column: Int) = if (isNull(column)) null else getLong(column)

    private fun Cursor.sizeOrNull(column: Int) = getInt(column).takeIf { it > 0 }

    public companion object {
        private val generations = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R

        private fun kind(mediaType: Int) =
            if (mediaType == FileColumns.MEDIA_TYPE_VIDEO) MediaKind.VIDEO else MediaKind.PHOTO

        /** Where other parts of Android find the item, such as a player or an app it is shared with. */
        public fun uriOf(
            key: MediaKey,
            kind: MediaKind,
        ): Uri {
            val collection =
                when (kind) {
                    MediaKind.PHOTO -> MediaStore.Images.Media.getContentUri(key.volume)
                    MediaKind.VIDEO -> MediaStore.Video.Media.getContentUri(key.volume)
                }
            return ContentUris.withAppendedId(collection, key.id)
        }
    }
}

/**
 * Emits once it listens to the media store, so that a look then misses nothing, and whenever something there may have
 * changed, at once and then in steps while much does.
 */
public fun mediaChanges(context: Context): Flow<Unit> =
    callbackFlow {
        val observer =
            object : ContentObserver(null) {
                override fun onChange(selfChange: Boolean) {
                    trySend(Unit)
                }
            }
        context.contentResolver.registerContentObserver(MediaStore.AUTHORITY_URI, true, observer)
        send(Unit)
        awaitClose { context.contentResolver.unregisterContentObserver(observer) }
    }.conflate().transform {
        emit(Unit)
        delay(BETWEEN_CHANGES)
    }

private val BETWEEN_CHANGES = 500.milliseconds

/** Opens the file of the media store at [uri] as it is; fails with a [FileNotFoundException] when it is not there. */
public fun ContentResolver.openUnconverted(uri: Uri): AssetFileDescriptor {
    val file =
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            openAssetFileDescriptor(uri, "r")
        } else {
            // From Android 12 on, apps that do not say they play HEVC may get videos converted.
            val unconverted = Bundle().apply { putBoolean(MediaStore.EXTRA_ACCEPT_ORIGINAL_MEDIA_FORMAT, true) }
            openTypedAssetFileDescriptor(uri, "*/*", unconverted)
        }
    return file ?: throw FileNotFoundException()
}
