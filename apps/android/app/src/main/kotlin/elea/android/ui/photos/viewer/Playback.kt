package elea.android.ui.photos.viewer

import android.content.Context
import android.media.MediaCodecList
import android.view.Surface
import androidx.activity.compose.LocalActivity
import androidx.annotation.OptIn
import androidx.compose.foundation.AndroidExternalSurfaceScope
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.net.toUri
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DataSource
import androidx.media3.datasource.DataSourceException
import androidx.media3.datasource.DataSpec
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.HttpDataSource
import androidx.media3.datasource.ResolvingDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.DefaultLoadControl
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.ClippingMediaSource
import androidx.media3.exoplayer.source.MediaSource
import androidx.media3.exoplayer.source.ProgressiveMediaSource
import androidx.media3.exoplayer.upstream.DefaultLoadErrorHandlingPolicy
import androidx.media3.exoplayer.upstream.LoadErrorHandlingPolicy
import elea.core.VideoTrim
import elea.media.Clip
import elea.media.MediaStoreIndex
import elea.store.Library
import elea.store.VideoAnswer
import elea.store.VideoCodec
import elea.store.VideoExtent
import elea.store.VideoFile
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import java.io.InterruptedIOException
import java.net.HttpURLConnection
import kotlin.time.Duration

/**
 * Plays the video of one asset, or the motion of a photo. That begins only with [replay] and has no sound: a finger on a
 * photo must not end the music that plays. With [standsAt] it stands still there until it is told to play. To be used
 * from the main thread.
 */
@Stable
@OptIn(UnstableApi::class)
internal class Playback(
    context: Context,
    private val source: VideoSource,
    isMotion: Boolean = false,
    original: Boolean = false,
    standsAt: Long? = null,
) : RetainObserver {
    enum class Phase { LOADING, PREPARING, READY, FAILED }

    var phase by mutableStateOf(Phase.LOADING)
        private set

    /** Whether it plays, or will as soon as it can. */
    var isPlaying by mutableStateOf(!isMotion && standsAt == null)
        private set

    /** Whether it stands still because the next part is not there yet. */
    var isWaiting by mutableStateOf(false)
        private set

    /** Whether it played to its end. */
    var hasEnded by mutableStateOf(false)
        private set

    /** Whether the surface shows the video, which until then is black. */
    var isVisible by mutableStateOf(false)
        private set

    /** Width over height of what it plays; null until that is known. */
    var ratio by mutableStateOf<Float?>(null)
        private set
    var isMuted by mutableStateOf(false)
        private set
    var position by mutableLongStateOf(standsAt ?: 0)
        private set
    var duration by mutableLongStateOf(0)
        private set

    /** Whether the phone could play the original in place of the light version. */
    var offersOriginal by mutableStateOf(original)
        private set
    var playsOriginal by mutableStateOf(original)
        private set

    /** Counts the tries to play; each asks the server anew. */
    var tries by mutableIntStateOf(0)
        private set

    /** Whether the phone's own copy did not play, so that only the server's is left. */
    private var ownFails = false
    private var playsOwn = false
    private var originalFails = false

    /** What of the video shows; null until the source has told. */
    private var extent: VideoExtent? = null

    /** What it plays of the server's. */
    private var video: VideoFile? = null

    /** What the server may send; less after the phone could not play what it said it could. */
    private var codecs = phoneCodecs()

    private val files = DefaultDataSource.Factory(context)
    private val server = OkHttpDataSource.Factory(source.calls)

    private val player =
        ExoPlayer
            .Builder(context)
            .setAudioAttributes(AudioAttributes.DEFAULT, !isMotion)
            .setHandleAudioBecomingNoisy(true)
            .setLoadControl(DefaultLoadControl.Builder().setBufferDurationsMs(FULL, FULL, START, AGAIN).build())
            .build()

    init {
        player.playWhenReady = isPlaying
        player.trackSelectionParameters =
            player.trackSelectionParameters
                .buildUpon()
                .setTrackTypeDisabled(C.TRACK_TYPE_AUDIO, isMotion)
                .build()
        player.addListener(
            object : Player.Listener {
                override fun onEvents(
                    player: Player,
                    events: Player.Events,
                ) {
                    hasEnded = player.playbackState == Player.STATE_ENDED
                    isPlaying = player.playWhenReady && !hasEnded
                    isWaiting = player.playbackState == Player.STATE_BUFFERING
                    if (player.playbackState == Player.STATE_READY) phase = Phase.READY
                    if (player.duration != C.TIME_UNSET) duration = player.duration
                }

                override fun onRenderedFirstFrame() {
                    isVisible = true
                }

                override fun onVideoSizeChanged(size: VideoSize) {
                    if (size.width > 0 && size.height > 0) {
                        ratio = size.width * size.pixelWidthHeightRatio / size.height
                    }
                }

                override fun onPlayerError(error: PlaybackException) = failed(error)
            },
        )
    }

    private fun failed(error: PlaybackException) {
        if (playsOwn) {
            ownFails = true
            tries += 1
            return
        }
        if (playsOriginal) {
            originalFails = true
            offersOriginal = false
            playOriginal(false)
            return
        }
        // From 3000 on the errors are about the file or decoding it, not about getting it.
        if (error.errorCode >= PlaybackException.ERROR_CODE_PARSING_CONTAINER_MALFORMED && codecs != EVERY_PHONE) {
            codecs = EVERY_PHONE
            tries += 1
        } else {
            isVisible = false
            phase = Phase.FAILED
        }
    }

    fun retry() {
        phase = Phase.LOADING
        ownFails = false
        tries += 1
    }

    /** Finds out whether there is an original to choose, once the light version plays. */
    suspend fun lookForOriginal() {
        if (phase != Phase.READY || offersOriginal || originalFails) return
        offersOriginal = video?.let { source.standsInForOriginal(it) } == true
    }

    /** Goes on from the same place in the original or the light version. */
    fun playOriginal(wanted: Boolean) {
        position = player.currentPosition
        playsOriginal = wanted
        tries += 1
    }

    /** Goes on at the same picture whenever another part of the video shows, or a file of its own has that part. */
    suspend fun followExtents() =
        source.extents.collect { next ->
            val before = extent
            extent = next
            // The phone's own copy stays the same.
            if (before == null || before == next || (playsOwn && before.part == next.part)) return@collect
            if (hasEnded) player.pause()
            position = next.placeOf(now, before)
            tries += 1
        }

    /** Begins to play the phone's own copy or else the server's. */
    suspend fun load() {
        // Another version of the video begins below the last picture of the one before.
        if (!isVisible) phase = Phase.LOADING
        val own = if (ownFails) null else source.own()
        playsOwn = own != null
        val extent = extent ?: source.extents.first().also { extent = it }
        val media =
            if (own != null) {
                val source = own.clip?.let { clip -> ResolvingDataSource.Factory(files, clip::within) } ?: files
                mediaSources(source)
                    .createMediaSource(MediaItem.fromUri(MediaStoreIndex.uriOf(own.media, own.kind)))
                    .clippedTo(extent.part)
            } else {
                val served = source.served(codecs, playsOriginal, extent)
                video = served
                served?.let {
                    val source = DataSource.Factory { ServedVideo(server.createDataSource(), it) { prepares() } }
                    mediaSources(source).createMediaSource(MediaItem.fromUri(it.best.toString())).clippedTo(extent.left)
                }
            }
        if (media == null) {
            phase = Phase.FAILED
            return
        }
        player.setMediaSource(media, position)
        player.prepare()
    }

    /** From the thread that loads the video. */
    private fun prepares() {
        phase = Phase.PREPARING
    }

    private fun mediaSources(source: DataSource.Factory) =
        ProgressiveMediaSource.Factory(source).setLoadErrorHandlingPolicy(Tries)

    /** The place it is at now, which [position] follows. */
    val now: Long get() = if (player.mediaItemCount == 0) position else player.currentPosition

    /** Keeps [position] up to date for as long as it runs. */
    suspend fun follow() {
        while (true) {
            if (phase == Phase.READY && !player.isScrubbingModeEnabled) position = player.currentPosition
            delay(100)
        }
    }

    fun show(surface: Surface) = player.setVideoSurface(surface)

    fun hide(surface: Surface) {
        isVisible = false
        player.clearVideoSurface(surface)
    }

    /** Plays from the start. */
    fun replay() {
        if (phase == Phase.FAILED) retry()
        if (player.currentPosition > 0) {
            // What the surface still shows is from later.
            isVisible = false
            player.seekTo(0)
        }
        isPlaying = true
        player.play()
    }

    fun toggle() = if (isPlaying) pause() else play()

    /** Goes on, from the start if it is at its end. */
    fun play() {
        if (player.playbackState == Player.STATE_ENDED) player.seekTo(0)
        hasEnded = false
        isPlaying = true
        player.play()
    }

    fun pause() = player.pause()

    fun mute(muted: Boolean) {
        isMuted = muted
        player.volume = if (muted) 0f else 1f
    }

    /** Stands still at [position]. */
    fun standAt(position: Long) {
        player.pause()
        this.position = position
        player.seekTo(position)
    }

    /** Goes to [position] while a finger is still looking for the place. */
    fun scrubTo(position: Long) {
        player.isScrubbingModeEnabled = true
        this.position = position
        player.seekTo(position)
    }

    fun endScrubbing() {
        player.isScrubbingModeEnabled = false
    }

    override fun onRetired() = player.release()

    override fun onUnused() = player.release()

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    private companion object {
        /** How much of a video it keeps ahead, and how much has to be there to begin and to go on, in milliseconds. */
        const val FULL = 50_000
        const val START = 500
        const val AGAIN = 2_000

        /** What Android requires every phone to decode. */
        val EVERY_PHONE = setOf(VideoCodec.H264, VideoCodec.AAC)
    }
}

private val MIME_TYPES =
    mapOf(
        VideoCodec.H264 to "video/avc",
        VideoCodec.HEVC to "video/hevc",
        VideoCodec.VP9 to "video/x-vnd.on2.vp9",
        VideoCodec.AV1 to "video/av01",
        VideoCodec.AAC to "audio/mp4a-latm",
        VideoCodec.MP3 to "audio/mpeg",
        VideoCodec.OPUS to "audio/opus",
    )

/** What this phone decodes. */
internal fun phoneCodecs(): Set<VideoCodec> {
    val decoded =
        MediaCodecList(MediaCodecList.REGULAR_CODECS)
            .codecInfos
            .filterNot { it.isEncoder }
            .flatMap { it.supportedTypes.asList() }
            .map { it.lowercase() }
            .toSet()
    return VideoCodec.entries.filterTo(mutableSetOf()) { MIME_TYPES[it] in decoded }
}

/** Where in this extent the picture is that is at [position] of the one [before]; 0 when it does not show any more. */
internal fun VideoExtent.placeOf(
    position: Long,
    before: VideoExtent,
): Long = (position + before.startMs - startMs).takeIf { it in 0..(part?.lengthMs ?: Long.MAX_VALUE) } ?: 0

/** Only the [part] of the video, which begins at 0 then; all of it for null. */
@OptIn(UnstableApi::class)
private fun MediaSource.clippedTo(part: VideoTrim?): MediaSource =
    if (part == null) {
        this
    } else {
        ClippingMediaSource
            .Builder(this)
            .setStartPositionMs(part.startMs)
            .setEndPositionMs(part.endMs)
            .build()
    }

/** A refusal stays one; only a broken connection is worth another try. */
@OptIn(UnstableApi::class)
private object Tries : DefaultLoadErrorHandlingPolicy() {
    override fun getRetryDelayMsFor(loadErrorInfo: LoadErrorHandlingPolicy.LoadErrorInfo): Long =
        if (loadErrorInfo.exception is HttpDataSource.InvalidResponseCodeException) {
            C.TIME_UNSET
        } else {
            super.getRetryDelayMsFor(loadErrorInfo)
        }
}

/** Loads the parts of [video] through [http]. */
@OptIn(UnstableApi::class)
private class ServedVideo(
    private val http: OkHttpDataSource,
    private val video: VideoFile,
    private val onPreparing: () -> Unit,
) : DataSource by http {
    override fun open(dataSpec: DataSpec): Long {
        var length = 0L
        var refusal: HttpDataSource.InvalidResponseCodeException? = null
        val answer =
            video.open(onPreparing, ::pause) { address, etag ->
                http.close()
                refusal = null
                val part = dataSpec.withUri(address.toString().toUri())
                try {
                    length = http.open(etag?.let { part.withAdditionalHeaders(mapOf("If-Match" to it)) } ?: part)
                    VideoAnswer(http.responseCode, http.header("ETag"), http.header("Retry-After"))
                } catch (e: HttpDataSource.InvalidResponseCodeException) {
                    refusal = e
                    VideoAnswer(e.responseCode, null, null)
                }
            }
        refusal?.let { throw it }
        // The server is still making it.
        if (answer.status == HttpURLConnection.HTTP_ACCEPTED) {
            throw DataSourceException(PlaybackException.ERROR_CODE_TIMEOUT)
        }
        return length
    }

    override fun getResponseHeaders() = http.responseHeaders

    private fun pause(time: Duration) =
        try {
            Thread.sleep(time.inWholeMilliseconds)
        } catch (_: InterruptedException) {
            // The player no longer wants it.
            throw InterruptedIOException()
        }

    private fun OkHttpDataSource.header(name: String) =
        responseHeaders.entries
            .firstOrNull { it.key.equals(name, ignoreCase = true) }
            ?.value
            ?.firstOrNull()
}

/** Turns a [request] for a part of the clip into one for that part of the file around it. */
@OptIn(UnstableApi::class)
private fun Clip.within(request: DataSpec): DataSpec {
    val part =
        part(request.position, request.length.takeIf { it != C.LENGTH_UNSET.toLong() })
            ?: throw DataSourceException(PlaybackException.ERROR_CODE_IO_READ_POSITION_OUT_OF_RANGE)
    return request
        .buildUpon()
        .setPosition(part.offset)
        .setLength(part.length)
        .build()
}

/** Where in the file up to [size] bytes from [position] of the clip on are, all of them without one; null past its end. */
internal fun Clip.part(
    position: Long,
    size: Long?,
): Clip? {
    val left = length - position
    return if (left > 0) Clip(offset + position, minOf(left, size ?: left)) else null
}

internal fun AndroidExternalSurfaceScope.playsOn(playback: Playback) =
    onSurface { surface, _, _ ->
        playback.show(surface)
        surface.onDestroyed { playback.hide(this) }
    }

/** Plays the video of [source] for as long as it is part of the interface, also while the phone is turned. */
@Composable
internal fun rememberPlayback(
    source: VideoSource,
    isMotion: Boolean = false,
    original: Boolean = false,
    standsAt: Long? = null,
): Playback {
    val context = LocalContext.current.applicationContext
    val activity = LocalActivity.current
    val playback = retain(source) { Playback(context, source, isMotion, original, standsAt) }
    LaunchedEffect(playback) { playback.followExtents() }
    LaunchedEffect(playback, playback.tries) { playback.load() }
    if (!isMotion) LaunchedEffect(playback) { playback.follow() }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { if (activity?.isChangingConfigurations != true) playback.pause() }
    return playback
}
