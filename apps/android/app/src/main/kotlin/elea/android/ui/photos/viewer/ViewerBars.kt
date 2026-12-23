package elea.android.ui.photos.viewer

import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import elea.android.R
import elea.android.ui.backup.LocalBackup
import elea.android.ui.backup.unsavedText
import elea.android.ui.components.EleaIcon
import elea.android.ui.photos.Action
import elea.android.ui.photos.ActionButtons
import elea.android.ui.photos.BarButton
import elea.android.ui.photos.FloatingBar
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Pill
import elea.android.ui.photos.TrashDialog
import elea.android.ui.photos.actionsFor
import elea.android.ui.photos.formatDuration
import elea.android.ui.photos.pickedOf
import elea.store.Asset
import elea.store.Library
import elea.store.PhoneFile
import elea.store.Timeline
import elea.store.TimelineView
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch

/** Buttons the bar has room for on a phone, next to the one for the information. */
private const val MOST_BUTTONS = 5

/** What the viewer shows, as far as it is known. */
internal sealed interface Subject {
    data class OnServer(
        val asset: Asset,
    ) : Subject

    data class OnPhone(
        val key: Long,
        val file: PhoneFile,
    ) : Subject
}

/** Has something at any time, also while a file becomes an asset of the server. */
private fun subject(
    library: Library,
    key: Long,
): Flow<Subject> =
    combine(library.asset(key), library.phone.file(key)) { asset, file ->
        asset?.let(Subject::OnServer) ?: file?.let { Subject.OnPhone(key, it) }
    }.filterNotNull()

/** The bars that float over the photo at [index]; a tap on it hides them, and the system's with them. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun BoxScope.ViewerBars(
    state: ViewerState,
    timeline: Timeline,
    index: Int,
    view: TimelineView,
    library: Library,
    labels: Labels,
    playback: Playback?,
    live: LivePhoto?,
    onAction: (Action, Long) -> Unit,
) {
    val key = timeline.key(index)
    val shown = pickedOf(timeline, index..index) { true } ?: return
    val isMember by library.hasSharedLibrary.collectAsState(false)
    val subject by remember(library, key) { subject(library, key) }.collectAsState(null)
    val asset = (subject as? Subject.OnServer)?.asset
    val file = (subject as? Subject.OnPhone)?.takeIf { it.key == key }?.file
    val scope = rememberCoroutineScope()
    var informs by rememberSaveable { mutableStateOf(false) }
    var trashes by remember(key) { mutableStateOf(false) }
    // The room the system's bars take when they show, so that these stay in place while those go.
    val insets = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout)

    SystemBars(state.controls || state.closing)
    AnimatedVisibility(
        state.showsBars,
        Modifier
            .align(Alignment.TopCenter)
            .windowInsetsPadding(insets)
            .padding(12.dp)
            .widthIn(max = 480.dp),
        enter = fadeIn(),
        exit = fadeOut(),
    ) {
        Column(Modifier, Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
            FloatingBar {
                BarButton(R.drawable.lucide_x, stringResource(R.string.viewer_close)) { scope.launch { state.close() } }
                Title(timeline, index, asset, labels, Modifier.weight(1f).padding(end = 16.dp))
            }
            if (live != null) LiveBadge(live, playback)
            Pill(file?.let { unsavedText(LocalBackup.current, it.media) }, isLocal = true)
        }
    }
    AnimatedVisibility(
        state.showsBars,
        Modifier
            .align(Alignment.BottomCenter)
            .windowInsetsPadding(insets)
            .padding(12.dp)
            .widthIn(max = 480.dp),
        enter = fadeIn(),
        exit = fadeOut(),
    ) {
        Column(verticalArrangement = Arrangement.spacedBy(8.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            if (live == null && playback?.phase == Playback.Phase.READY) PlaybackBar(playback)
            FloatingBar {
                ActionButtons(actionsFor(view, shown, isMember), MOST_BUTTONS) { action ->
                    if (action == Action.TRASH) trashes = true else onAction(action, key)
                }
                BarButton(R.drawable.lucide_info, stringResource(R.string.viewer_info)) { informs = true }
            }
        }
    }
    if (trashes) {
        TrashDialog(
            shown,
            labels,
            onConfirm = {
                trashes = false
                onAction(Action.TRASH, key)
            },
            onDismiss = { trashes = false },
        )
    }
    if (informs) subject?.let { InfoSheet(it, library, labels, onDismiss = { informs = false }) }
}

@Composable
private fun Title(
    timeline: Timeline,
    index: Int,
    asset: Asset?,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    val takenAt = timeline.takenAt(index)
    Column(modifier) {
        Text(
            labels.day(takenAt),
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.titleSmall,
        )
        Text(
            // The asset before it may still be there for a moment.
            listOfNotNull(labels.time(takenAt), asset?.takeIf { it.key == timeline.key(index) }?.place?.city)
                .joinToString(" · "),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

/** Says that the photo has motion and plays it once. */
@Composable
private fun LiveBadge(
    live: LivePhoto,
    playback: Playback?,
) {
    val fails = playback?.phase == Playback.Phase.FAILED
    val waits = live.plays && playback?.isVisible != true && !fails
    val plays = stringResource(R.string.viewer_live_play)
    Button(
        live::play,
        Modifier.semantics {
            if (fails) liveRegion = LiveRegionMode.Polite
            onClick(plays, null)
        },
        colors =
            ButtonDefaults.buttonColors(
                MaterialTheme.colorScheme.inverseSurface,
                MaterialTheme.colorScheme.inverseOnSurface,
            ),
        contentPadding = PaddingValues(start = 12.dp, end = 14.dp),
    ) {
        if (waits) {
            CircularProgressIndicator(Modifier.size(16.dp), LocalContentColor.current, 2.dp)
        } else {
            EleaIcon(R.drawable.lucide_circle_dot_dashed, null, size = 16.dp)
        }
        Spacer(Modifier.width(6.dp))
        Text(stringResource(if (fails) R.string.viewer_live_failed else R.string.viewer_live))
    }
}

@Composable
private fun PlaybackBar(playback: Playback) {
    FloatingBar {
        if (playback.isPlaying) {
            BarButton(R.drawable.lucide_pause, stringResource(R.string.video_pause), playback::toggle)
        } else {
            BarButton(R.drawable.lucide_play, stringResource(R.string.video_play), playback::toggle)
        }
        val time = "${formatDuration(playback.position)} / ${formatDuration(playback.duration)}"
        val label = stringResource(R.string.video_position)
        Slider(
            value = playback.position.toFloat(),
            onValueChange = { playback.scrubTo(it.toLong()) },
            modifier =
                Modifier.weight(1f).semantics {
                    contentDescription = label
                    stateDescription = time
                },
            colors = SliderDefaults.colors(inactiveTrackColor = MaterialTheme.colorScheme.surfaceContainerHigh),
            valueRange = 0f..playback.duration.coerceAtLeast(1).toFloat(),
            onValueChangeFinished = playback::endScrubbing,
        )
        Text(
            time,
            Modifier.padding(start = 12.dp),
            maxLines = 1,
            style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
        )
        if (playback.isMuted) {
            BarButton(R.drawable.lucide_volume_x, stringResource(R.string.video_unmute)) { playback.mute(false) }
        } else {
            BarButton(R.drawable.lucide_volume_2, stringResource(R.string.video_mute)) { playback.mute(true) }
        }
    }
}

/** Shows or hides the system's bars for as long as the viewer is open. */
@Composable
private fun SystemBars(visible: Boolean) {
    val window = LocalActivity.current?.window ?: return
    val view = LocalView.current
    val bars = remember(window, view) { WindowCompat.getInsetsController(window, view) }
    DisposableEffect(bars, visible) {
        if (!visible) {
            bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            bars.hide(WindowInsetsCompat.Type.systemBars())
        }
        onDispose { bars.show(WindowInsetsCompat.Type.systemBars()) }
    }
}
