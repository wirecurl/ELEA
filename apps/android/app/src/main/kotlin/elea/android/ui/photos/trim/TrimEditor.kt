package elea.android.ui.photos.trim

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.AndroidEmbeddedExternalSurface
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.photos.Labels
import elea.android.ui.photos.edit.BarLayout
import elea.android.ui.photos.edit.CloseOnceSaved
import elea.android.ui.photos.edit.DiscardDialog
import elea.android.ui.photos.edit.EditorFrame
import elea.android.ui.photos.edit.FollowBack
import elea.android.ui.photos.edit.PhotoEdits
import elea.android.ui.photos.edit.SaveButton
import elea.android.ui.photos.edit.SidePanel
import elea.android.ui.photos.edit.Tall
import elea.android.ui.photos.edit.unlessRefused
import elea.android.ui.photos.viewer.LibraryVideo
import elea.android.ui.photos.viewer.Playback
import elea.android.ui.photos.viewer.Progress
import elea.android.ui.photos.viewer.playsOn
import elea.android.ui.photos.viewer.rememberPlayback
import elea.core.VideoTrim
import elea.store.Asset
import elea.store.EditState
import elea.store.Library
import elea.store.TRIMMING_SINCE
import elea.store.TrimEntry
import kotlin.math.roundToInt

/** So close to the end of the part it counts as there, and plays from the start again, in milliseconds. */
private const val NEAR = 20

/** From which on a later begin of the file is worth a word, in milliseconds. */
private const val NOTICED = 100

/** Each picture of the strip costs a piece of the video. */
private const val MOST_PICTURES = 24

/** Chooses which part of the video of [asset] shows, over everything else, until [onClose]. */
@Composable
internal fun TrimEditor(
    asset: Asset,
    library: Library,
    edits: PhotoEdits,
    labels: Labels,
    onClose: () -> Unit,
) {
    val whole = asset.wholeMs?.takeIf { it > 0 }
    EditorFrame(stringResource(R.string.trim_title)) { onBack ->
        if (whole == null) {
            FollowBack(onBack, onClose)
            NoLength(onClose)
        } else {
            val saved = asset.trim?.part ?: VideoTrim.whole(whole)
            val state = rememberSaveable(asset.key, saver = TrimState.Saver) { TrimState(whole, saved) }
            val playback = rememberPlayback(LibraryVideo(library, asset.key, isWhole = true), standsAt = saved.startMs)
            KeepsTo(state, playback)
            Editor(asset, library, state, playback, edits.isSaving, labels, onBack, onClose) {
                playback.pause()
                state.settle()
                edits.trim(asset.key, state.part.takeUnless { state.isWhole })
            }
        }
    }
    CloseOnceSaved(edits, onClose)
}

/** Has [playback] stop where the part ends. */
@Composable
private fun KeepsTo(
    state: TrimState,
    playback: Playback,
) = LaunchedEffect(state, playback, playback.isPlaying) {
    while (playback.isPlaying) {
        withFrameNanos {}
        if (playback.now >= state.part.endMs) playback.standAt(state.part.endMs)
    }
}

@Composable
private fun Editor(
    asset: Asset,
    library: Library,
    state: TrimState,
    playback: Playback,
    isSaving: Boolean,
    labels: Labels,
    onBack: (Float) -> Unit,
    onClose: () -> Unit,
    onSave: () -> Unit,
) {
    var asks by rememberSaveable { mutableStateOf(false) }
    val leave = { if (state.isChanged) asks = true else onClose() }
    // What asks first does not go along with the finger.
    FollowBack({ if (!state.isChanged) onBack(it) }) { if (!isSaving) leave() }
    var showsHistory by rememberSaveable { mutableStateOf(false) }
    val closeHistory = { showsHistory = false }
    BackHandler(showsHistory, closeHistory)

    /** Shows the picture at the edge that moved. */
    val change = { change: () -> Unit ->
        val before = state.part
        change()
        val after = state.part
        if (after != before) playback.standAt(if (after.startMs != before.startMs) after.startMs else after.endMs)
    }
    val bar: @Composable () -> Unit = {
        BarLayout(Modifier.fillMaxWidth().padding(horizontal = 4.dp)) {
            IconAction(R.drawable.lucide_x, stringResource(R.string.edit_close), enabled = !isSaving, onClick = leave)
            Row {
                IconAction(
                    R.drawable.lucide_undo_2,
                    stringResource(R.string.undo),
                    enabled = state.canUndo && !isSaving,
                ) { change(state::undo) }
                IconAction(
                    R.drawable.lucide_redo_2,
                    stringResource(R.string.edit_redo),
                    enabled = state.canRedo && !isSaving,
                ) { change(state::redo) }
                MoreMenu(state, onHistory = { showsHistory = true }) {
                    change { state.change(VideoTrim.whole(state.wholeMs)) }
                }
            }
            // Saved again, a part the server could not make is tried once more.
            SaveButton(!isSaving && (state.isChanged || asset.trim?.state == EditState.FAILED), isSaving, onSave)
        }
    }
    val controls: @Composable () -> Unit = {
        Controls(asset, library, state, playback, labels) { edge, at ->
            change { state.move(edge, at).also { state.settle() } }
        }
    }
    val history: @Composable (Modifier) -> Unit = { modifier ->
        TrimHistoryPanel(
            state,
            ask = { library.trimHistory(asset.key) ?: emptyList<TrimEntry>() },
            labels,
            onChoose = { change { state.change(it) } },
            closeHistory,
            modifier,
        )
    }
    BoxWithConstraints(Modifier.fillMaxSize().safeDrawingPadding()) {
        val (width, height) = maxWidth to maxHeight
        val isBeside = height < Tall || width > height * 1.2f
        Row {
            Column(Modifier.weight(1f).fillMaxHeight(), horizontalAlignment = Alignment.CenterHorizontally) {
                bar()
                Stage(asset, state, playback, Modifier.weight(1f))
                if (showsHistory && !isBeside) history(Modifier.height(height / 2)) else controls()
            }
            if (showsHistory && isBeside) {
                history(Modifier.width(SidePanel.coerceAtMost(width / 2)).fillMaxHeight())
            }
        }
    }
    if (asks) {
        DiscardDialog(
            stringResource(R.string.trim_discard_text),
            onDiscard = {
                asks = false
                onClose()
            },
            onDismiss = { asks = false },
        )
    }
}

/** What is seldom wanted. */
@Composable
private fun MoreMenu(
    state: TrimState,
    onHistory: () -> Unit,
    onReset: () -> Unit,
) {
    var isOpen by remember { mutableStateOf(false) }
    Box {
        IconAction(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.more_actions)) { isOpen = true }
        DropdownMenu(isOpen, onDismissRequest = { isOpen = false }) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.history_title)) },
                onClick = {
                    isOpen = false
                    onHistory()
                },
                leadingIcon = { EleaIcon(R.drawable.lucide_rotate_ccw_clock, null, size = 20.dp) },
            )
            DropdownMenuItem(
                text = { Text(stringResource(R.string.action_reset_edit)) },
                onClick = {
                    isOpen = false
                    onReset()
                },
                enabled = !state.isWhole,
                leadingIcon = { EleaIcon(R.drawable.lucide_rotate_ccw, null, size = 20.dp) },
            )
        }
    }
}

/** The video, which a tap plays or stops as the button does. */
@Composable
private fun Stage(
    asset: Asset,
    state: TrimState,
    playback: Playback,
    modifier: Modifier,
) = Box(
    modifier.fillMaxWidth().padding(8.dp).pointerInput(playback, state) {
        detectTapGestures { playback.toggleIn(state.part) }
    },
    Alignment.Center,
) {
    val shape = asset.width?.let { width -> asset.height?.let { width.toFloat() / it } }
    AndroidEmbeddedExternalSurface(Modifier.aspectRatio(playback.ratio ?: shape ?: (16f / 9))) { playsOn(playback) }
    Progress(playback)
}

/** Plays the [part] from where it is, or from its start if that is beside it. */
private fun Playback.toggleIn(part: VideoTrim) {
    if (isPlaying) return pause()
    if (now !in part.startMs - NEAR..<part.endMs - NEAR) standAt(part.startMs)
    play()
}

@Composable
private fun Controls(
    asset: Asset,
    library: Library,
    state: TrimState,
    playback: Playback,
    labels: Labels,
    onSet: (Edge, Long) -> Unit,
) = Column(
    Modifier.widthIn(max = 960.dp).fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 12.dp),
    Arrangement.spacedBy(8.dp),
) {
    val isReady = playback.phase == Playback.Phase.READY
    Strip(asset, library, state, playback, labels, onSet)
    Row(verticalAlignment = Alignment.CenterVertically) {
        val (icon, name) =
            if (playback.isPlaying) {
                R.drawable.lucide_pause to R.string.video_pause
            } else {
                R.drawable.lucide_play to R.string.video_play
            }
        IconAction(icon, stringResource(name), enabled = isReady) { playback.toggleIn(state.part) }
        IconAction(R.drawable.lucide_arrow_left_to_line, stringResource(R.string.trim_start_here), enabled = isReady) {
            onSet(Edge.START, playback.now)
        }
        IconAction(R.drawable.lucide_arrow_right_to_line, stringResource(R.string.trim_end_here), enabled = isReady) {
            onSet(Edge.END, playback.now)
        }
        Column(Modifier.weight(1f).padding(start = 8.dp, end = 4.dp), horizontalAlignment = Alignment.End) {
            val (part, whole) = state.part to state.wholeMs
            val digits = "tnum"
            Text(
                "${labels.exactTime(part.startMs)} – ${labels.exactTime(part.endMs)}",
                textAlign = TextAlign.End,
                style = MaterialTheme.typography.titleSmall.copy(fontFeatureSettings = digits),
            )
            Text(
                stringResource(R.string.trim_length, labels.exactTime(part.lengthMs), labels.exactTime(whole)),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.End,
                style = MaterialTheme.typography.bodySmall.copy(fontFeatureSettings = digits),
            )
        }
    }
    val delay = asset.trim?.takeIf { it.part == state.part }?.delayMs ?: 0
    if (delay >= NOTICED) {
        Text(
            stringResource(R.string.trim_delay, labels.seconds(delay)),
            Modifier.padding(horizontal = 4.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

@Composable
private fun Strip(
    asset: Asset,
    library: Library,
    state: TrimState,
    playback: Playback,
    labels: Labels,
    onSet: (Edge, Long) -> Unit,
) = BoxWithConstraints(Modifier.fillMaxWidth()) {
    val ratio = playback.ratio
    // Once it plays, the server has made what there is to take pictures of.
    val count =
        if (playback.phase != Playback.Phase.READY || ratio == null) {
            null
        } else {
            ((maxWidth - HandleWidth * 2) / (StripHeight * ratio)).roundToInt().coerceIn(1, MOST_PICTURES)
        }
    val height = with(LocalDensity.current) { StripHeight.roundToPx() }
    val film by rememberFilm(library, asset.key, state.wholeMs, count, height)
    TrimStrip(
        state,
        film,
        count,
        place = { playback.position },
        labels,
        onMove = { edge, at ->
            if (playback.isPlaying) playback.pause()
            if (edge != null) state.move(edge, at)
            playback.scrubTo(edge?.let(state.part::at) ?: at)
        },
        onSettle = { edge ->
            playback.endScrubbing()
            if (edge != null) state.settle()
        },
        onSet = { edge, at -> if (edge == null) playback.standAt(at) else onSet(edge, at) },
    )
}

/** Without knowing how long it is, the server takes no part of a video. */
@Composable
private fun NoLength(onClose: () -> Unit) =
    Box(Modifier.fillMaxSize().safeDrawingPadding()) {
        Box(Modifier.padding(4.dp)) {
            IconAction(R.drawable.lucide_x, stringResource(R.string.edit_close), onClick = onClose)
        }
        Text(
            stringResource(R.string.trim_no_length),
            Modifier.align(Alignment.Center).padding(32.dp),
            textAlign = TextAlign.Center,
        )
    }

/** Whether the server of the [library] trims videos. One that did not when it was last asked is asked again. */
@Composable
internal fun trimsVideos(library: Library): Boolean {
    val level by library.serverEditing.level.collectAsStateWithLifecycle()
    LaunchedEffect(library) { if (level < TRIMMING_SINCE) unlessRefused { library.serverEditing.refresh() } }
    return level >= TRIMMING_SINCE
}
