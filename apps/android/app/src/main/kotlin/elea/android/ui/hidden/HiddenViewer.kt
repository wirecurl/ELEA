package elea.android.ui.hidden

import android.graphics.Bitmap
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.AndroidEmbeddedExternalSurface
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.IconAction
import elea.android.ui.components.SystemBars
import elea.android.ui.photos.FloatingBar
import elea.android.ui.photos.GridState
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Pill
import elea.android.ui.photos.Placeholders
import elea.android.ui.photos.viewer.BackCloses
import elea.android.ui.photos.viewer.Follows
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.LiveButton
import elea.android.ui.photos.viewer.LivePhoto
import elea.android.ui.photos.viewer.LiveSurface
import elea.android.ui.photos.viewer.Note
import elea.android.ui.photos.viewer.PhotoPager
import elea.android.ui.photos.viewer.PlayButton
import elea.android.ui.photos.viewer.Playback
import elea.android.ui.photos.viewer.PlaybackBar
import elea.android.ui.photos.viewer.Progress
import elea.android.ui.photos.viewer.ViewerState
import elea.android.ui.photos.viewer.Zoom
import elea.android.ui.photos.viewer.drawPhoto
import elea.android.ui.photos.viewer.measures
import elea.android.ui.photos.viewer.photoGestures
import elea.android.ui.photos.viewer.playsOn
import elea.android.ui.photos.viewer.rememberPlayback
import elea.android.ui.photos.viewer.tileOnScreen
import elea.store.HiddenPhoto
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.time.Duration.Companion.seconds

/** One photo or video of the [shelf] over the [grid] it came out of. [onActivity] is told while a video plays. */
@Composable
internal fun HiddenViewer(
    state: ViewerState,
    grid: GridState,
    shelf: HiddenShelf,
    desk: HiddenDesk,
    labels: Labels,
    online: Boolean,
    onActivity: () -> Unit,
    onAction: (HiddenAction, HiddenPhoto) -> Unit,
) {
    val timeline = shelf.timeline
    val index = state.indexIn(timeline)
    // The last one is gone.
    if (index == null) return LaunchedEffect(state) { state.close() }
    val photo = shelf.photos[index]

    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val placeholders = remember { Placeholders() }
    val pager = rememberPagerState(index) { timeline.size }
    SideEffect { state.aspect = photo.ratio }
    Follows(state, timeline, pager, onTurn = grid::reveal)
    BackCloses(state)

    var plays by retain(photo.key) { mutableStateOf(false) }
    val live = if (photo.isLive) retain(photo.key) { LivePhoto() } else null
    val video = HiddenVideo(desk.area, photo.id)
    val playback =
        when {
            live != null -> rememberPlayback(video, live)
            plays -> rememberPlayback(video)
            else -> null
        }
    if (playback?.isPlaying == true) {
        LaunchedEffect(playback) {
            while (true) {
                onActivity()
                delay(PLAYING)
            }
        }
    }

    val stand = { page: Int -> desk.images.arrivals.let { _ -> desk.images[timeline.key(page)] } }
    Box(Modifier.fillMaxSize().measures(state)) {
        PhotoPager(
            state,
            timeline,
            pager,
            tile = { grid.tileOnScreen(index) },
            glowOf = { placeholders.orBlurred(timeline, it, stand(it)) },
        ) { page ->
            val isCurrent = page == index
            val shown = shelf.photos[page]
            key(shown.key) {
                Leaf(
                    state,
                    shown,
                    labels.tile(timeline, page),
                    desk,
                    online,
                    isCurrent,
                    stand = { stand(page) ?: placeholders[timeline, page] },
                    playback.takeIf { isCurrent },
                    live.takeIf { isCurrent },
                    onPlay = { plays = true },
                    // Those next to it would come into view when it shrinks.
                    Modifier
                        .drawWithContent { if (isCurrent || state.turns) drawContent() }
                        .photoGestures(
                            state,
                            scope,
                            zooms = !shown.isVideo,
                            holdable = live.takeIf { isCurrent },
                            haptics,
                        ) { pager.currentPageOffsetFraction != 0f },
                )
            }
        }
        HiddenBars(state, photo, labels, playback, live, desk.isBusy, onClose = { scope.launch { state.close() } }) {
            onAction(it, photo)
        }
    }
}

/** How often a video that plays counts as somebody being there. */
private val PLAYING = 10.seconds

@Composable
private fun Leaf(
    state: ViewerState,
    photo: HiddenPhoto,
    label: String,
    desk: HiddenDesk,
    online: Boolean,
    isCurrent: Boolean,
    stand: () -> Bitmap?,
    playback: Playback?,
    live: LivePhoto?,
    onPlay: () -> Unit,
    modifier: Modifier,
) {
    val preview by rememberPreview(desk, photo, online)
    val ratio = photo.ratio
    val place = { if (isCurrent) state.place() else Frame(state.room.width, state.room.height, ratio).place(Zoom()) }
    val toggles = stringResource(R.string.viewer_toggle_controls)
    val moves = stringResource(R.string.viewer_live_play)
    val video = playback.takeIf { photo.isVideo }
    Box(
        modifier.fillMaxSize().semantics {
            contentDescription = label
            role = Role.Image
            onClick(toggles) {
                state.controls = !state.controls
                true
            }
            if (live != null) {
                customActions =
                    listOf(
                        CustomAccessibilityAction(moves) {
                            live.play()
                            true
                        },
                    )
            }
        },
        Alignment.Center,
    ) {
        if (video != null) AndroidEmbeddedExternalSurface(Modifier.aspectRatio(ratio)) { playsOn(video) }
        Spacer(
            Modifier.fillMaxSize().drawPhoto(place) {
                if (video?.isVisible == true) null else preview.image ?: stand()
            },
        )
        if (live != null && playback != null) LiveSurface(live, playback, ratio, state.room, place)
        when {
            video != null -> Progress(video)
            photo.isVideo -> PlayButton(onPlay)
            preview.isMissing && stand() == null -> Note(stringResource(R.string.viewer_no_preview))
        }
    }
}

private class Preview(
    val image: Bitmap? = null,
    val isMissing: Boolean = false,
)

/** The large picture once it is there; tried again when the server is back. */
@Composable
private fun rememberPreview(
    desk: HiddenDesk,
    photo: HiddenPhoto,
    online: Boolean,
): State<Preview> =
    produceState(Preview(), desk, photo.id, online) {
        if (value.image == null) value = desk.preview(photo).let { Preview(it, isMissing = it == null) }
    }

/** The bars over a [photo]: when it was taken, how long it stays in the trash, and what to do with it. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun BoxScope.HiddenBars(
    state: ViewerState,
    photo: HiddenPhoto,
    labels: Labels,
    playback: Playback?,
    live: LivePhoto?,
    isBusy: Boolean,
    onClose: () -> Unit,
    onAction: (HiddenAction) -> Unit,
) {
    // The room the system's bars take when they show, so that these stay in place while those go.
    val insets = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout)
    val floating = Modifier.windowInsetsPadding(insets).padding(12.dp).widthIn(max = 480.dp)
    SystemBars(state.controls || state.closing)
    AnimatedVisibility(state.showsBars, Modifier.align(Alignment.TopCenter), enter = fadeIn(), exit = fadeOut()) {
        Column(floating, Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
            FloatingBar {
                IconAction(R.drawable.lucide_x, stringResource(R.string.viewer_close), onClick = onClose)
                Column(Modifier.weight(1f).padding(end = if (live == null) 16.dp else 8.dp)) {
                    Text(
                        labels.day(photo.takenAt),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Text(
                        listOfNotNull(
                            labels.time(photo.takenAt),
                            stringResource(R.string.tile_raw).takeIf { photo.isRaw },
                        ).joinToString(" · "),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                if (live != null) LiveButton(live, playback)
            }
            val fails = live != null && playback?.phase == Playback.Phase.FAILED
            Pill(if (fails) stringResource(R.string.viewer_live_failed) else null, fails = true)
            val inTrash = stringResource(R.string.hidden_in_trash)
            Pill(photo.expiry?.let { (listOf(inTrash) + labels.expiry(it)).joinToString(" · ") })
        }
    }
    AnimatedVisibility(state.showsBars, Modifier.align(Alignment.BottomCenter), enter = fadeIn(), exit = fadeOut()) {
        Column(
            floating.onSizeChanged { state.barsHeight = it.height },
            Arrangement.spacedBy(8.dp),
            Alignment.CenterHorizontally,
        ) {
            if (live == null && playback?.phase == Playback.Phase.READY) PlaybackBar(playback)
            FloatingBar { HiddenActions(listOf(photo), enabled = !isBusy, onAction) }
        }
    }
}
