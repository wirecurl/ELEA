package elea.store

import elea.core.ApiClient
import okhttp3.HttpUrl
import kotlin.time.Duration
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds
import kotlin.time.TimeSource

/** What the server answers to a player: its [status], the `ETag` and the `Retry-After` header. */
public data class VideoAnswer(
    val status: Int,
    val etag: String?,
    val retryAfter: String?,
)

/**
 * The file of a video that one player gets, from its first request to its last: what is at an address may change
 * meanwhile, and the bytes of two files must not mix. That is the version at [light], which starts at once, or while
 * there is none what the player decodes of the video at [best]. To be used from one thread at a time.
 */
public class VideoFile internal constructor(
    private val light: HttpUrl?,
    public val best: HttpUrl,
) {
    private class Begun(
        val address: HttpUrl,
        val etag: String?,
    )

    @Volatile private var begun: Begun? = null

    /** Whether the player has the light version. */
    public val isLight: Boolean get() = begun?.let { it.address == light } == true

    /**
     * Has [request] ask for a part of the file, as far as given only of the one with this `ETag`, and gives the answer.
     * While the server makes the only version the player decodes, this blocks after [onPreparing] and asks again.
     */
    public fun open(
        onPreparing: () -> Unit,
        pause: (Duration) -> Unit,
        request: (HttpUrl, String?) -> VideoAnswer,
    ): VideoAnswer {
        begun?.let { return request(it.address, it.etag) }
        val started = TimeSource.Monotonic.markNow()
        while (true) {
            val answer = light?.let { begin(it, request) }?.takeIf { it.isThere } ?: begin(best, request)
            if (answer.status != ACCEPTED || started.elapsedNow() > LONGEST_TRANSCODE) return answer
            onPreparing()
            pause((answer.retryAfter?.toLongOrNull() ?: 1).coerceIn(1, 30).seconds)
        }
    }

    private fun begin(
        address: HttpUrl,
        request: (HttpUrl, String?) -> VideoAnswer,
    ): VideoAnswer = request(address, null).also { if (it.isThere) begun = Begun(address, it.etag) }

    private val VideoAnswer.isThere get() = status in 200..299 && status != ACCEPTED

    private companion object {
        const val ACCEPTED = 202
        val LONGEST_TRANSCODE = 10.minutes
    }
}

/**
 * The [extent] of the video at [path] below the server's address, unless the [original] is wanted its light version.
 */
internal fun ApiClient.videoOf(
    path: String,
    codecs: Set<VideoCodec>,
    original: Boolean,
    extent: VideoExtent = VideoExtent(),
): VideoFile {
    val query = mapOf("codecs" to codecs.joinToString(",") { it.text }) + extent.query
    return VideoFile(
        light = if (original) null else url("$path/video", query + ("quality" to "light")),
        best = url("$path/video", query),
    )
}
