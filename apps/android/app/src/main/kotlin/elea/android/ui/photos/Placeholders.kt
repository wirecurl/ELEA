package elea.android.ui.photos

import android.graphics.Bitmap
import android.util.LruCache
import elea.store.Timeline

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
        val pixels = timeline.thumbhash(index)?.let(::decodeThumbhash)
        val image = pixels?.let { Bitmap.createBitmap(it.argb, it.width, it.height, Bitmap.Config.ARGB_8888) }
        entries.put(key, Entry(version, image))
        return image
    }
}
