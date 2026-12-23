package elea.android.ui.photos

import android.graphics.Bitmap
import android.util.LruCache
import androidx.core.graphics.scale
import elea.store.Timeline

/** The blurred image that a thumbhash stands for; null for a damaged one. */
internal fun placeholder(thumbhash: ByteArray): Bitmap? =
    decodeThumbhash(thumbhash)?.let { Bitmap.createBitmap(it.argb, it.width, it.height, Bitmap.Config.ARGB_8888) }

/** So few pixels that only the colours are left; by halves, so that each of them counts. */
private fun blurred(image: Bitmap): Bitmap {
    var small = image
    while (maxOf(small.width, small.height) > BLURRED_PIXELS) {
        small = small.scale((small.width / 2).coerceAtLeast(1), (small.height / 2).coerceAtLeast(1))
    }
    return small
}

private const val BLURRED_PIXELS = 8

/** Placeholders decoded as they are drawn: a few microseconds each, so that no frame ever shows an empty tile. */
internal class Placeholders {
    private class Entry(
        val version: Int,
        val image: Bitmap?,
    )

    private val entries = LruCache<Long, Entry>(500)

    operator fun get(
        timeline: Timeline,
        index: Int,
    ): Bitmap? {
        val key = timeline.key(index)
        val version = timeline.version(index)
        entries[key]?.let { if (it.version == version) return it.image }
        val image = timeline.thumbhash(index)?.let(::placeholder)
        entries.put(key, Entry(version, image))
        return image
    }

    /** The same, made from the [thumbnail] of what the server has not seen yet and so has no thumbhash. */
    fun orBlurred(
        timeline: Timeline,
        index: Int,
        thumbnail: Bitmap?,
    ): Bitmap? =
        this[timeline, index] ?: thumbnail?.let(::blurred)?.also {
            entries.put(timeline.key(index), Entry(timeline.version(index), it))
        }
}
