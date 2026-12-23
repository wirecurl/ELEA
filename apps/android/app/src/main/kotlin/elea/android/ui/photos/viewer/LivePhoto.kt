package elea.android.ui.photos.viewer

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.AndroidEmbeddedExternalSurface
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.graphicsLayer
import elea.android.ui.theme.Motion
import elea.store.Library
import kotlinx.coroutines.flow.first

/** What sets a photo with motion going: a finger that holds it, or the wish to see it once. */
@Stable
internal class LivePhoto {
    /** Whether it was to play at all yet; from then on it has a player. */
    var isAwake by mutableStateOf(false)
        private set

    /** Whether it is to play now. It shows the still until it does. */
    var plays by mutableStateOf(false)
        private set
    private var isHeld = false

    fun play() {
        isAwake = true
        plays = true
    }

    fun hold() {
        isHeld = true
        play()
    }

    /** A finger left the photo; one that did not hold it ends nothing. */
    fun letGo() {
        if (isHeld) stop()
    }

    fun stop() {
        isHeld = false
        plays = false
    }
}

/** The player of [live], which begins anew each time that is to play; null as long as it never was. */
@Composable
internal fun rememberPlayback(
    library: Library,
    key: Long,
    live: LivePhoto,
): Playback? {
    if (!live.isAwake) return null
    val playback = rememberPlayback(library, key, isMotion = true)
    LaunchedEffect(playback, live.plays) {
        if (!live.plays) return@LaunchedEffect playback.pause()
        playback.replay()
        // At its end, when it cannot play, and when the app goes out of sight.
        snapshotFlow { playback.isPlaying && playback.phase != Playback.Phase.FAILED }.first { !it }
        live.stop()
    }
    return playback
}

/**
 * The motion over the still at [place], which fades in with its first frame and out again. It may show less of the scene
 * than the still, whose edges then stay.
 */
@Composable
internal fun LiveSurface(
    live: LivePhoto,
    playback: Playback,
    ratio: Float,
    room: Size,
    place: () -> Rect,
) {
    val shown by animateFloatAsState(if (live.plays && playback.isVisible) 1f else 0f, Motion.control())
    Box(
        Modifier.aspectRatio(ratio).graphicsLayer {
            val rect = place()
            scaleX = rect.width / size.width
            scaleY = scaleX
            translationX = rect.center.x - room.center.x
            translationY = rect.center.y - room.center.y
            alpha = shown
        },
        Alignment.Center,
    ) {
        AndroidEmbeddedExternalSurface(Modifier.aspectRatio(playback.ratio ?: ratio)) { playsOn(playback) }
    }
}
