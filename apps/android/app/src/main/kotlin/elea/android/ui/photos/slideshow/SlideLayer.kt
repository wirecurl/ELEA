package elea.android.ui.photos.slideshow

import android.animation.ValueAnimator
import android.graphics.Bitmap
import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.foundation.AndroidEmbeddedExternalSurface
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.graphicsLayer
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.LibraryVideo
import elea.android.ui.photos.viewer.LivePhoto
import elea.android.ui.photos.viewer.LiveSurface
import elea.android.ui.photos.viewer.Playback
import elea.android.ui.photos.viewer.Zoom
import elea.android.ui.photos.viewer.drawPhoto
import elea.android.ui.photos.viewer.playsOn
import elea.android.ui.photos.viewer.rememberPlayback
import elea.store.Library
import kotlinx.coroutines.flow.first
import kotlin.time.Duration

/**
 * One slide in a [room] as large as the screen, which fades in over the one before. While it [isShown] and the slideshow
 * [runs], a video plays to its end, a photo stays for [time] and one with motion moves once; a video that is not ready
 * yet is a photo. Then the next one follows. All of it waits while the app is out of sight.
 */
@Composable
internal fun SlideLayer(
    show: Slideshow<Bitmap>,
    slide: Slide,
    room: Size,
    isShown: Boolean,
    runs: Boolean,
    time: Duration,
    library: Library,
) {
    val (timeline, index) = slide.timeline to slide.index
    val alpha = remember { Animatable(if (show.under == null) 1f else 0f) }
    LaunchedEffect(alpha, isShown) {
        alpha.animateTo(1f, tween(FADE))
        if (isShown) show.covered()
    }

    val video = if (timeline.isVideo(index)) rememberPlayback(LibraryVideo(library, slide.key)) else null
    val live =
        if (timeline.isLive(index) && ValueAnimator.areAnimatorsEnabled()) retain(slide.key) { LivePhoto() } else null
    val motion = live?.let { rememberPlayback(LibraryVideo(library, slide.key), it) }
    val isPlayable = video?.phase == Playback.Phase.READY
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    if (video != null) LaunchedEffect(video, show.isMuted) { video.mute(show.isMuted) }
    LaunchedEffect(show.turn, isShown, runs, isPlayable, time) {
        if (!isShown || !runs) {
            video?.pause()
            live?.stop()
            return@LaunchedEffect
        }
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            if (video != null && isPlayable) {
                video.play()
                snapshotFlow { video.isPlaying }.first { !it }
                if (video.hasEnded) {
                    show.next()
                } else if (lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED)) {
                    // Another app took the sound, or the headphones came off.
                    show.isPaused = true
                }
            } else {
                if (show.isFresh) live?.play()
                show.linger(time)
                if (live != null) snapshotFlow { live.plays }.first { !it }
                show.next()
            }
        }
    }

    val ratio = timeline.ratio(index)
    val place = { Frame(room.width, room.height, ratio).place(Zoom()) }
    Box(
        Modifier.fillMaxSize().graphicsLayer { this.alpha = alpha.value }.background(MaterialTheme.colorScheme.scrim),
        Alignment.Center,
    ) {
        if (video != null) AndroidEmbeddedExternalSurface(Modifier.aspectRatio(ratio)) { playsOn(video) }
        Spacer(
            Modifier.fillMaxSize().drawPhoto(place) {
                if (video?.isVisible == true) null else show.picture(slide)
            },
        )
        if (live != null && motion != null) LiveSurface(live, motion, ratio, room, place)
    }
}

/** How long one fades in over the other, in milliseconds. */
private const val FADE = 600
