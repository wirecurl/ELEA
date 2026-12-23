package elea.android.ui.photos.viewer

import android.content.Context
import android.media.MediaCodecList
import android.view.Surface
import androidx.activity.compose.LocalActivity
import androidx.annotation.OptIn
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
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.datasource.DefaultDataSource
import androidx.media3.datasource.okhttp.OkHttpDataSource
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import elea.core.ApiException
import elea.media.MediaKind
import elea.media.MediaStoreIndex
import elea.store.Library
import elea.store.VideoCodec
import kotlinx.coroutines.delay

/** Plays the video of one asset. To be used from the main thread. */
@Stable
@OptIn(UnstableApi::class)
internal class Playback(
    context: Context,
    private val library: Library,
    private val key: Long,
) : RetainObserver {
    enum class Phase { LOADING, PREPARING, READY, FAILED }

    var phase by mutableStateOf(Phase.LOADING)
        private set

    /** Whether it plays, or will as soon as it can. */
    var isPlaying by mutableStateOf(true)
        private set

    /** Whether the surface shows the video, which until then is black. */
    var isVisible by mutableStateOf(false)
        private set
    var isMuted by mutableStateOf(false)
        private set
    var position by mutableLongStateOf(0)
        private set
    var duration by mutableLongStateOf(0)
        private set

    /** Counts the tries to play; each asks the server anew. */
    var tries by mutableIntStateOf(0)
        private set

    /** Whether the phone's own copy did not play, so that only the server's is left. */
    private var ownFails = false
    private var playsOwn = false

    /** What the server may send; less after the phone could not play what it said it could. */
    private var codecs = phoneCodecs()

    private val player =
        ExoPlayer
            .Builder(context)
            .setMediaSourceFactory(
                DefaultMediaSourceFactory(DefaultDataSource.Factory(context, OkHttpDataSource.Factory(library.calls))),
            ).setAudioAttributes(AudioAttributes.DEFAULT, true)
            .setHandleAudioBecomingNoisy(true)
            .build()

    init {
        player.playWhenReady = true
        player.addListener(
            object : Player.Listener {
                override fun onEvents(
                    player: Player,
                    events: Player.Events,
                ) {
                    isPlaying = player.playWhenReady && player.playbackState != Player.STATE_ENDED
                    if (player.duration != C.TIME_UNSET) duration = player.duration
                }

                override fun onRenderedFirstFrame() {
                    isVisible = true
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
        ownFails = false
        tries += 1
    }

    /** Begins to play the phone's own copy or else asks the server for the video. */
    suspend fun load() {
        phase = Phase.LOADING
        val own = if (ownFails) null else library.phone.picture(key)?.takeIf { it.kind == MediaKind.VIDEO }
        playsOwn = own != null
        val address =
            if (own != null) {
                MediaStoreIndex.uriOf(own.media, own.kind).toString()
            } else {
                try {
                    library.video(key, codecs, onPreparing = { phase = Phase.PREPARING })?.toString()
                } catch (_: ApiException) {
                    null
                }
            }
        if (address == null) {
            phase = Phase.FAILED
            return
        }
        player.setMediaItem(MediaItem.fromUri(address), position)
        player.prepare()
        phase = Phase.READY
    }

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

    fun toggle() {
        when {
            isPlaying -> {
                player.pause()
            }

            player.playbackState == Player.STATE_ENDED -> {
                player.seekTo(0)
                player.play()
            }

            else -> {
                player.play()
            }
        }
    }

    fun pause() = player.pause()

    fun mute(muted: Boolean) {
        isMuted = muted
        player.volume = if (muted) 0f else 1f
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
        /** What Android requires every phone to decode. */
        val EVERY_PHONE = setOf(VideoCodec.H264, VideoCodec.AAC)

        fun phoneCodecs(): Set<VideoCodec> {
            val decoded =
                MediaCodecList(MediaCodecList.REGULAR_CODECS)
                    .codecInfos
                    .filterNot { it.isEncoder }
                    .flatMap { it.supportedTypes.asList() }
                    .map { it.lowercase() }
                    .toSet()
            return VideoCodec.entries.filterTo(mutableSetOf()) { MIME_TYPES[it] in decoded }
        }

        val MIME_TYPES =
            mapOf(
                VideoCodec.H264 to "video/avc",
                VideoCodec.HEVC to "video/hevc",
                VideoCodec.VP9 to "video/x-vnd.on2.vp9",
                VideoCodec.AV1 to "video/av01",
                VideoCodec.AAC to "audio/mp4a-latm",
                VideoCodec.MP3 to "audio/mpeg",
                VideoCodec.OPUS to "audio/opus",
            )
    }
}

/** Plays the video of the asset [key] for as long as it is part of the interface, also while the phone is turned. */
@Composable
internal fun rememberPlayback(
    library: Library,
    key: Long,
): Playback {
    val context = LocalContext.current.applicationContext
    val activity = LocalActivity.current
    val playback = retain(library, key) { Playback(context, library, key) }
    LaunchedEffect(playback, playback.tries) { playback.load() }
    LaunchedEffect(playback) { playback.follow() }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { if (activity?.isChangingConfigurations != true) playback.pause() }
    return playback
}
