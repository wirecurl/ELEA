package elea.android.ui.photos.viewer

import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.systemBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.SnackbarHostState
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
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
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
import elea.android.ui.corrections.CorrectionEdits
import elea.android.ui.people.OnPhoto
import elea.android.ui.people.PeopleEdits
import elea.android.ui.photos.Action
import elea.android.ui.photos.ActionButtons
import elea.android.ui.photos.BarButton
import elea.android.ui.photos.FloatingBar
import elea.android.ui.photos.Labels
import elea.android.ui.photos.PhotoSource
import elea.android.ui.photos.Pill
import elea.android.ui.photos.TrashDialog
import elea.android.ui.photos.actionsFor
import elea.android.ui.photos.formatDuration
import elea.android.ui.photos.pickedOf
import elea.store.Asset
import elea.store.Change
import elea.store.EditState
import elea.store.Timeline
import elea.store.TimelineView
import kotlinx.coroutines.launch

/** Buttons the bar has room for on a phone, next to the one for the information. */
private const val MOST_BUTTONS = 5

/**
 * The bars that float over the photo [shown]; a tap on it hides them, and the system's with them. What it belongs to
 * stands [above] the actions.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun BoxScope.ViewerBars(
    state: ViewerState,
    shown: Shown,
    subject: Subject?,
    photos: PhotoSource,
    labels: Labels,
    messages: SnackbarHostState,
    edits: PeopleEdits,
    corrections: CorrectionEdits,
    playback: Playback?,
    live: LivePhoto?,
    look: OriginalLook?,
    onAction: (Action) -> Unit,
    onChange: (Change, Int) -> Unit,
    above: @Composable () -> Unit,
) {
    val library = photos.library
    val (timeline, index) = shown.timeline to shown.index
    val key = shown.key
    // What is done here is done to this photo alone, also if a stack shows as it.
    val picked = pickedOf(timeline, index..index) { true }?.copy(photos = 1) ?: return
    val isMember by library.hasSharedLibrary.collectAsState(false)
    val asset = (subject as? Subject.OnServer)?.asset
    val file = (subject as? Subject.OnPhone)?.file
    val isPhoto = asset != null && !timeline.isVideo(index)
    val canChange = isPhoto && photos.view != TimelineView.TRASH
    // The server knows faces by the picture it has, which is another one.
    val canFrame = canChange && !asset.isRedrawn
    val scope = rememberCoroutineScope()
    var informs by rememberSaveable { mutableStateOf(false) }
    var trashes by remember(key) { mutableStateOf(false) }
    // The room the system's bars take when they show, so that these stay in place while those go.
    val insets = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout)

    val isRawPair = asset?.isRawPair == true

    SystemBars(state.controls || state.closing)
    Column(
        Modifier
            .align(Alignment.TopCenter)
            .windowInsetsPadding(insets)
            .padding(12.dp)
            .widthIn(max = 480.dp),
        Arrangement.spacedBy(8.dp),
        Alignment.CenterHorizontally,
    ) {
        AnimatedVisibility(state.showsBars, enter = fadeIn(), exit = fadeOut()) {
            Column(Modifier, Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
                FloatingBar {
                    BarButton(R.drawable.lucide_x, stringResource(R.string.viewer_close)) {
                        scope.launch { state.close() }
                    }
                    Title(
                        timeline,
                        index,
                        asset,
                        labels,
                        Modifier.weight(1f).padding(end = if (live == null && !isRawPair && !isPhoto) 16.dp else 8.dp),
                    )
                    if (asset != null && isRawPair) DisplaySwitch(asset, onChange)
                    if (live != null) LiveButton(live, playback)
                    if (isPhoto) NamesButton(state)
                }
                if (look?.exists == true) EditedChip(look)
                val fails = live != null && playback?.phase == Playback.Phase.FAILED
                Pill(if (fails) stringResource(R.string.viewer_live_failed) else null, fails = true)
                val edit = asset?.edit?.takeUnless { asset.isRedrawn && !asset.lacksLight }
                Pill(stringResource(R.string.viewer_edit_pending).takeIf { edit?.state == EditState.PENDING })
                Pill(
                    stringResource(R.string.viewer_edit_failed).takeIf { edit?.state == EditState.FAILED },
                    fails = true,
                )
                Pill(file?.let { unsavedText(LocalBackup.current, it.media) }, isLocal = true)
            }
        }
        val note = look?.note?.takeUnless { state.closing }
        // The chip says as much.
        val text = note?.takeUnless { state.showsBars && it in setOf(OriginalNote.SHOWN, OriginalNote.LOADING) }?.text
        Pill(text?.let { stringResource(it) }, fails = note == OriginalNote.FAILED)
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
        Column(
            Modifier.onSizeChanged { state.barsHeight = it.height },
            Arrangement.spacedBy(8.dp),
            Alignment.CenterHorizontally,
        ) {
            AnimatedVisibility(state.names && canFrame, enter = fadeIn(), exit = fadeOut()) {
                FilledTonalButton(
                    { state.frame(face = null) },
                    contentPadding = ButtonDefaults.ButtonWithIconContentPadding,
                    elevation = ButtonDefaults.elevatedButtonElevation(),
                ) {
                    EleaIcon(R.drawable.lucide_user_plus, null, Modifier.padding(end = 8.dp), 20.dp)
                    Text(stringResource(R.string.face_add))
                }
            }
            above()
            if (live == null && playback?.phase == Playback.Phase.READY) PlaybackBar(playback)
            FloatingBar {
                val offers =
                    actionsFor(
                        photos.view,
                        picked,
                        isMember,
                        ofPerson = photos.person != null,
                        alone = true,
                        isEdited = asset?.edit != null,
                        takenOut = photos.takesOut,
                    )
                ActionButtons(offers, MOST_BUTTONS) { action ->
                    if (action == Action.TRASH) trashes = true else onAction(action)
                }
                BarButton(R.drawable.lucide_info, stringResource(R.string.viewer_info)) { informs = true }
            }
        }
    }
    if (trashes) {
        TrashDialog(
            picked,
            labels,
            onConfirm = {
                trashes = false
                onAction(Action.TRASH)
            },
            onDismiss = { trashes = false },
        )
    }
    // What it asks for a correction takes its place.
    if (informs && corrections.question == null) {
        subject?.let {
            val canCorrect = photos.view != TimelineView.TRASH
            val onPhoto =
                OnPhoto(
                    point = { face ->
                        informs = false
                        state.point(face)
                    },
                    frame =
                        { face: Long? ->
                            informs = false
                            state.frame(face)
                        }.takeIf { canFrame },
                )
            InfoSheet(
                it,
                library,
                labels,
                messages,
                edits,
                corrections.takeIf { canCorrect },
                onPhoto.takeIf { canChange },
                onResetEdit = { onAction(Action.RESET_EDIT) }.takeIf { canChange },
            ) { informs = false }
        }
    }
}

private val OriginalNote.text: Int
    get() =
        when (this) {
            OriginalNote.SAME -> R.string.viewer_original_same
            OriginalNote.LOADING -> R.string.viewer_original_loading
            OriginalNote.SHOWN -> R.string.viewer_original
            OriginalNote.FAILED -> R.string.viewer_original_failed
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
            listOfNotNull(
                labels.time(takenAt),
                stringResource(R.string.tile_raw).takeIf { asset?.shown?.isRaw == true },
                asset?.place?.city,
                timeline.entry(index)?.addedBy?.let { stringResource(R.string.info_contributor, it) },
            ).joinToString(" · "),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

/** Shows who is who on the photos. */
@Composable
private fun NamesButton(state: ViewerState) {
    val label = stringResource(R.string.viewer_names)
    IconToggleButton(
        state.names || state.pointed != null,
        onCheckedChange = { state.toggleNames() },
        Modifier.semantics { contentDescription = label },
    ) { EleaIcon(R.drawable.lucide_scan_face, null) }
}

/** Says that the photo has motion and plays it once. */
@Composable
private fun LiveButton(
    live: LivePhoto,
    playback: Playback?,
) {
    val waits = live.plays && playback?.isVisible != true && playback?.phase != Playback.Phase.FAILED
    val label = stringResource(R.string.viewer_live_play)
    // One button in both states, so that TalkBack stays on it.
    IconButton(live::play, Modifier.semantics { contentDescription = label }) {
        if (waits) {
            CircularProgressIndicator(Modifier.size(20.dp), LocalContentColor.current, 2.dp)
        } else {
            EleaIcon(R.drawable.lucide_circle_dot_dashed, null)
        }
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
