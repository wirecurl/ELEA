package elea.android.ui.photos.viewer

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
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.backup.LocalBackup
import elea.android.ui.backup.unsavedText
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.IconSwitch
import elea.android.ui.components.Named
import elea.android.ui.components.SystemBars
import elea.android.ui.components.announced
import elea.android.ui.components.rememberSliderPlace
import elea.android.ui.corrections.CorrectionEdits
import elea.android.ui.people.OnPhoto
import elea.android.ui.people.PeopleEdits
import elea.android.ui.photos.Action
import elea.android.ui.photos.ActionButtons
import elea.android.ui.photos.FloatingBar
import elea.android.ui.photos.Labels
import elea.android.ui.photos.PhotoSource
import elea.android.ui.photos.Pill
import elea.android.ui.photos.TrashDialog
import elea.android.ui.photos.actionsFor
import elea.android.ui.photos.copies.makesCopies
import elea.android.ui.photos.editingLevel
import elea.android.ui.photos.formatDuration
import elea.android.ui.photos.pickedOf
import elea.android.ui.photos.text.PhotoText
import elea.android.ui.photos.text.TextActions
import elea.android.ui.photos.text.placedOn
import elea.android.ui.photos.text.wholeText
import elea.android.ui.photos.versions.VersionNote
import elea.store.Asset
import elea.store.Change
import elea.store.EditState
import elea.store.TRIMMING_SINCE
import elea.store.Timeline
import elea.store.TimelineView
import elea.store.VERSIONS_SINCE
import kotlinx.coroutines.launch

/** Buttons the bar has room for on a phone, next to the one for the information. */
private const val MOST_BUTTONS = 5

/**
 * The bars that float over the photo [shown]; a tap on it hides them, and the system's with them. What it belongs to
 * stands [above] the actions, and what looks through its [versions] in the place of all that.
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
    text: PhotoText?,
    textActions: TextActions,
    versions: (@Composable () -> Unit)?,
    versionNote: VersionNote?,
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
    val colour by library.copiedColour.collectAsState()
    val editing = editingLevel(library, VERSIONS_SINCE)
    val copies = makesCopies(library)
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
                    IconAction(R.drawable.lucide_x, stringResource(R.string.viewer_close)) {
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
                    if (live != null && versions == null) LiveButton(live, playback)
                    if (state.names && canFrame && versions == null) {
                        IconAction(R.drawable.lucide_user_plus, stringResource(R.string.face_add)) {
                            state.frame(face = null)
                        }
                    }
                    if (isPhoto && versions == null) NamesButton(state)
                }
                if (look?.exists == true && versions == null) EditedChip(look)
                val fails = live != null && playback?.phase == Playback.Phase.FAILED
                Pill(if (fails) stringResource(R.string.viewer_live_failed) else null, fails = true)
                val edit = asset?.edit?.takeUnless { asset.isRedrawn && !asset.lacksLight }
                Pill(stringResource(R.string.viewer_edit_pending).takeIf { edit?.state == EditState.PENDING })
                Pill(
                    stringResource(R.string.viewer_edit_failed).takeIf { edit?.state == EditState.FAILED },
                    fails = true,
                )
                Pill(
                    stringResource(R.string.viewer_trim_failed).takeIf { asset?.trim?.state == EditState.FAILED },
                    fails = true,
                )
                Pill(file?.let { unsavedText(LocalBackup.current, it.media) }, isLocal = true)
            }
        }
        val note = look?.note?.takeUnless { state.closing }
        // The chip says as much.
        val hasChip = state.showsBars && versions == null
        val text = note?.takeUnless { hasChip && it in setOf(OriginalNote.SHOWN, OriginalNote.LOADING) }?.text
        Pill(text?.let { stringResource(it) }, fails = note == OriginalNote.FAILED)
        val waits = isLate(versionNote == VersionNote.LOADING)
        val said = versionNote?.takeUnless { state.closing || note != null || (it == VersionNote.LOADING && !waits) }
        Pill(said?.let { stringResource(it.text) }, Modifier.announced(), fails = said == VersionNote.FAILED)
        val full = state.fullSize.takeUnless { state.closing || note != null }
        Pill(full?.let { stringResource(it.text) }, fails = full != null && full != FullSize.Note.LOADING)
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
            if (versions != null) {
                versions()
            } else {
                if (text?.exists == true) {
                    FloatingBar(Modifier.align(Alignment.End)) {
                        val isOn = state.text == true
                        if (isOn && text.lines.isNotEmpty()) {
                            IconAction(R.drawable.lucide_copy, stringResource(R.string.viewer_text_copy)) {
                                textActions.copy(text.lines.placedOn(aspect = 1f).wholeText())
                            }
                        }
                        val (icon, label) = text.icon to stringResource(text.label)
                        IconSwitch(icon, label, isOn) { state.toggleText() }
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
                            ofContent = photos.content,
                            alone = true,
                            isEdited = asset?.edit != null || asset?.trim != null,
                            takenOut = photos.takesOut,
                            cover = photos.ofCover(key),
                            hasColour = colour != null,
                            trims = editing >= TRIMMING_SINCE,
                            copies = copies,
                            hasVersions =
                                editing >= VERSIONS_SINCE && asset != null &&
                                    (asset.edit != null || asset.versions.isNotEmpty()),
                        )
                    val quality: (@Composable (() -> Unit) -> Unit)? =
                        playback?.takeIf { live == null && it.offersOriginal }?.let {
                            { close ->
                                QualityItem(it.playsOriginal) {
                                    close()
                                    state.keepOriginal(!it.playsOriginal)
                                    it.playOriginal(!it.playsOriginal)
                                }
                            }
                        }
                    ActionButtons(offers, MOST_BUTTONS, quality) { action ->
                        if (action == Action.TRASH) trashes = true else onAction(action)
                    }
                    IconAction(R.drawable.lucide_info, stringResource(R.string.viewer_info)) { informs = true }
                }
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
                onResetEdit = { onAction(Action.RESET_EDIT) }.takeIf { canCorrect },
            ) { informs = false }
        }
    }
}

private val PhotoText.icon: Int
    get() = if (hasLines) R.drawable.lucide_scan_text else R.drawable.lucide_scan_qr_code

private val PhotoText.label: Int
    get() =
        when {
            !hasCodes -> R.string.viewer_text
            !hasLines -> R.string.viewer_code_in_photo
            else -> R.string.viewer_text_and_code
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
                asset?.place?.let(labels::city),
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
    val isOn = state.names || state.pointed != null
    IconSwitch(R.drawable.lucide_scan_face, stringResource(R.string.viewer_names), isOn) { state.toggleNames() }
}

/** Says that the photo has motion and plays it once. */
@Composable
internal fun LiveButton(
    live: LivePhoto,
    playback: Playback?,
) {
    val waits = live.plays && playback?.isVisible != true && playback?.phase != Playback.Phase.FAILED
    val label = stringResource(R.string.viewer_live_play)
    // One button in both states, so that TalkBack stays on it.
    Named(label) {
        IconButton(live::play, Modifier.semantics { contentDescription = label }) {
            if (isLate(waits)) {
                CircularProgressIndicator(Modifier.size(20.dp), LocalContentColor.current, 2.dp)
            } else {
                EleaIcon(R.drawable.lucide_circle_dot_dashed, null)
            }
        }
    }
}

/** Plays the video from its original instead of the light version, or that again. */
@Composable
private fun QualityItem(
    isOriginal: Boolean,
    onClick: () -> Unit,
) = DropdownMenuItem(
    text = { Text(stringResource(R.string.video_original)) },
    onClick = onClick,
    Modifier.semantics {
        role = Role.Checkbox
        toggleableState = ToggleableState(isOriginal)
    },
    leadingIcon = { EleaIcon(R.drawable.lucide_video, null, size = 20.dp) },
    trailingIcon = { if (isOriginal) EleaIcon(R.drawable.lucide_check, null, size = 20.dp) },
)

@Composable
internal fun PlaybackBar(playback: Playback) {
    FloatingBar {
        if (playback.isPlaying) {
            IconAction(R.drawable.lucide_pause, stringResource(R.string.video_pause), onClick = playback::toggle)
        } else {
            IconAction(R.drawable.lucide_play, stringResource(R.string.video_play), onClick = playback::toggle)
        }
        val time = "${formatDuration(playback.position)} / ${formatDuration(playback.duration)}"
        val label = stringResource(R.string.video_position)
        Slider(
            rememberSliderPlace(playback.position.toFloat(), 0f..playback.duration.coerceAtLeast(1).toFloat()),
            onValueChange = { playback.scrubTo(it.toLong()) },
            modifier =
                Modifier.weight(1f).semantics {
                    contentDescription = label
                    stateDescription = time
                },
            colors = SliderDefaults.colors(inactiveTrackColor = MaterialTheme.colorScheme.surfaceContainerHigh),
            onValueChangeFinished = playback::endScrubbing,
        )
        Text(
            time,
            Modifier.padding(start = 12.dp),
            maxLines = 1,
            style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
        )
        if (playback.isMuted) {
            IconAction(R.drawable.lucide_volume_x, stringResource(R.string.video_unmute)) { playback.mute(false) }
        } else {
            IconAction(R.drawable.lucide_volume_2, stringResource(R.string.video_mute)) { playback.mute(true) }
        }
    }
}
