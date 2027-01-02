package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Color
import elea.android.ui.photos.decoding
import elea.core.ApiException
import elea.core.PhotoPerson
import elea.engine.Cells
import elea.store.Library
import kotlinx.coroutines.async
import kotlinx.coroutines.awaitAll
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.withContext

/** The longest side of a map, as in `crates/color/src/subject.rs`. */
private const val MOST_CELLS = 1024

/** The status of an answer that had no map in it all the same. */
private const val OK = 200

/** Where the server found a subject of a photo, by the [name] that masks have for it. */
internal class FoundSubject(
    val name: String,
    /** The picture in grey, as it is kept. */
    val content: ByteArray,
    /** How much of each place in the photo it is. */
    val cells: Cells,
) {
    companion object {
        /** Null for what is no such picture. */
        fun of(
            name: String,
            content: ByteArray,
        ): FoundSubject? {
            val options = BitmapFactory.Options().apply { inJustDecodeBounds = true }
            BitmapFactory.decodeByteArray(content, 0, content.size, options)
            val sides = 1..MOST_CELLS
            if (options.outWidth !in sides || options.outHeight !in sides) return null
            options.inJustDecodeBounds = false
            options.inPreferredConfig = Bitmap.Config.ARGB_8888
            val picture = BitmapFactory.decodeByteArray(content, 0, content.size, options) ?: return null
            val pixels = IntArray(picture.width * picture.height)
            picture.getPixels(pixels, 0, picture.width, 0, 0, picture.width, picture.height)
            val cells = Cells(picture.width, ByteArray(pixels.size) { Color.red(pixels[it]).toByte() })
            picture.recycle()
            return FoundSubject(name, content, cells)
        }
    }
}

/** Finds a subject by its name, on the server only if it is to `fetch` it; null when it cannot be had. */
internal typealias FindSubject = suspend (name: String, fetch: Boolean) -> FoundSubject?

/** Finds those in the photo with this [key]. */
internal fun subjectsOf(
    library: Library,
    key: Long,
): FindSubject =
    { name, fetch ->
        unlessRefused { library.subjectMaps.map(key, name, fetch) }?.let { FoundSubject.of(name, it) }
    }

/**
 * How much of each place in the photo with this [key] is what the server has under this [name]. Fails with an
 * [ApiException], also when that cannot be read.
 */
internal suspend fun cellsOf(
    library: Library,
    key: Long,
    name: String,
): Cells {
    val map = library.subjectMaps.map(key, name)
    return withContext(decoding) { map?.let { FoundSubject.of(name, it) } }?.cells ?: throw ApiException.Unexpected(OK)
}

/**
 * These [persons] in the photo with this [key], each with their map, without which no mask of them could be drawn. Fails
 * with an [ApiException], also when one of the maps cannot be read.
 */
internal suspend fun foundOf(
    library: Library,
    key: Long,
    persons: List<PhotoPerson>,
): List<FoundPerson> =
    coroutineScope {
        persons
            .map { person ->
                async {
                    val cells = cellsOf(library, key, person.map)
                    // Drawing would otherwise wait for the first tint.
                    withContext(decoding) { FoundPerson(person, cells).also { it.tint } }
                }
            }.awaitAll()
    }
