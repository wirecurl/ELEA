package elea.android.ui.photos

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.setValue
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.launch

/** Images to show, the most urgent first, each at least [pixels] wide and high. */
internal class Wanted(
    val keys: LongArray,
    val versions: IntArray,
    val pixels: Int,
)

/** Where images come from. Both answer null for an image that cannot be had. */
internal interface ImageSource<T> {
    /** Reads the image if the phone has it. */
    suspend fun find(
        key: Long,
        pixels: Int,
    ): T?

    /** Gets the image from the server. */
    suspend fun fetch(
        key: Long,
        pixels: Int,
    ): T?
}

/**
 * Loads what is wanted into memory, up to [limit] bytes as [sizeOf] counts them. What is no longer wanted before it
 * arrived is dropped. An image whose version changed stays until the new one is there.
 *
 * To be used from one thread, which [scope] runs on; the source leaves it for its work.
 */
internal class ImageLoader<T : Any>(
    private val scope: CoroutineScope,
    private val source: ImageSource<T>,
    private val limit: Long,
    private val sizeOf: (T) -> Int,
) {
    private class Entry<T>(
        val image: T,
        val version: Int,
        val pixels: Int,
    )

    /** In the order of their last use. */
    private val memory = LinkedHashMap<Long, Entry<T>>(16, 0.75f, true)
    private var used = 0L

    private var wanted = Wanted(LongArray(0), IntArray(0), 0)
    private var fetches = false
    private val wantedKeys = HashSet<Long>()

    private val lookups = HashMap<Long, Job>()
    private val downloads = HashMap<Long, Job>()

    /** Versions the phone does not have, and those the server did not give either. */
    private val absent = HashMap<Long, Int>()
    private val failed = HashMap<Long, Int>()

    /** Changes with every image that arrives, so what draws them does so again. */
    var arrivals by mutableIntStateOf(0)
        private set

    operator fun get(key: Long): T? = memory[key]?.image

    /** Replaces what was wanted before. Without [fetch] only what the phone has is loaded. */
    fun want(
        images: Wanted,
        fetch: Boolean,
    ) {
        wanted = images
        fetches = fetch
        wantedKeys.clear()
        images.keys.forEach { wantedKeys += it }
        for (jobs in listOf(lookups, downloads)) {
            jobs.filterKeys { it !in wantedKeys }.forEach { (key, job) ->
                job.cancel()
                jobs -= key
            }
        }
        start()
    }

    /** Asks again for images that could not be had. */
    fun retry() {
        failed.clear()
        start()
    }

    private fun start() {
        for (at in wanted.keys.indices) {
            if (lookups.size >= LOOKUPS && (!fetches || downloads.size >= DOWNLOADS)) return
            val key = wanted.keys[at]
            val version = wanted.versions[at]
            val entry = memory[key]
            when {
                entry != null && entry.version == version && entry.pixels >= wanted.pixels -> {
                    continue
                }

                key in lookups || key in downloads -> {
                    continue
                }

                absent[key] != version -> {
                    if (lookups.size < LOOKUPS) load(lookups, key, version, source::find) { absent[key] = version }
                }

                fetches && failed[key] != version && downloads.size < DOWNLOADS -> {
                    load(downloads, key, version, source::fetch) { failed[key] = version }
                }
            }
        }
    }

    private fun load(
        jobs: HashMap<Long, Job>,
        key: Long,
        version: Int,
        from: suspend (Long, Int) -> T?,
        missing: () -> Unit,
    ) {
        val pixels = wanted.pixels
        jobs[key] =
            scope.launch {
                val image = from(key, pixels)
                jobs -= key
                if (image == null) missing() else keep(key, Entry(image, version, pixels))
                start()
            }
    }

    private fun keep(
        key: Long,
        entry: Entry<T>,
    ) {
        memory.put(key, entry)?.let { used -= sizeOf(it.image) }
        used += sizeOf(entry.image)
        absent -= key
        val oldest = memory.entries.iterator()
        while (used > limit && oldest.hasNext()) {
            val (old, value) = oldest.next()
            // Dropping these would only load them again.
            if (old in wantedKeys) continue
            used -= sizeOf(value.image)
            oldest.remove()
        }
        arrivals += 1
    }

    private companion object {
        /** Reading and decoding keeps this many threads busy, which leaves some for drawing. */
        const val LOOKUPS = 4

        /** Requests under way at once; on their own, so that a slow server does not hold up what the phone has. */
        const val DOWNLOADS = 8
    }
}
