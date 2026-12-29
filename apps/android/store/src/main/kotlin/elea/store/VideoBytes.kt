package elea.store

import okhttp3.Call
import okhttp3.Request
import java.io.Closeable
import java.io.IOException
import java.net.HttpURLConnection
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlin.time.Duration

/** So many bytes are asked for at once, and so many such blocks are kept. */
private const val BLOCK = 256 * 1024
private const val MOST_BLOCKS = 16

/**
 * The bytes of a [video] in any order, for one that takes single pictures out of it: of the file only what is around
 * them is fetched. From another thread [close] ends a read that waits, which then fails as every later one.
 */
public class VideoBytes(
    private val calls: Call.Factory,
    private val video: VideoFile,
) : Closeable {
    private val closed = CountDownLatch(1)

    @Volatile private var call: Call? = null
    private var size: Long? = null
    private val blocks =
        object : LinkedHashMap<Long, ByteArray>(MOST_BLOCKS, 0.75f, true) {
            override fun removeEldestEntry(eldest: Map.Entry<Long, ByteArray>) = size > MOST_BLOCKS
        }

    /** How long the file is. Fails with an [IOException] when it cannot be had, as [read] does. */
    @Synchronized
    public fun size(): Long {
        size?.let { return it }
        block(0)
        return size ?: throw IOException("the server did not say how long the file is")
    }

    /**
     * Copies up to [count] bytes from [position] of the file on to [offset] of the [buffer]. How many, or -1 at its
     * end.
     */
    @Synchronized
    public fun read(
        position: Long,
        buffer: ByteArray,
        offset: Int,
        count: Int,
    ): Int {
        if (position >= size()) return -1
        val block = block(position / BLOCK)
        val from = (position % BLOCK).toInt()
        val copied = minOf(count, block.size - from)
        if (copied <= 0) throw IOException("the server sent less than it said")
        block.copyInto(buffer, offset, from, from + copied)
        return copied
    }

    override fun close() {
        closed.countDown()
        call?.cancel()
    }

    private fun block(number: Long): ByteArray {
        blocks[number]?.let { return it }
        var bytes: ByteArray? = null
        val first = number * BLOCK
        val range = "bytes=$first-${first + BLOCK - 1}"
        video.open(onPreparing = {}, ::pause) { address, etag ->
            val request = Request.Builder().url(address).header("Range", range)
            etag?.let { request.header("If-Match", it) }
            calls.newCall(request.build()).also(::begin).execute().use { response ->
                if (response.code == HttpURLConnection.HTTP_PARTIAL) {
                    size = response.header("Content-Range")?.substringAfterLast('/')?.toLongOrNull() ?: size
                    bytes = response.body.bytes()
                }
                VideoAnswer(response.code, response.header("ETag"), response.header("Retry-After"))
            }
        }
        return bytes?.also { blocks[number] = it } ?: throw IOException("the server did not send the video")
    }

    private fun begin(next: Call) {
        call = next
        // Closed just before, it would not have found this one.
        if (closed.count == 0L) next.cancel()
    }

    private fun pause(time: Duration) {
        if (closed.await(time.inWholeMilliseconds, TimeUnit.MILLISECONDS)) throw IOException("closed")
    }
}
