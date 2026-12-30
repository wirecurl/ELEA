package elea.android.ui.photos.viewer

import android.graphics.Bitmap
import androidx.compose.foundation.AndroidEmbeddedExternalSurface
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.photos.Labels
import elea.android.ui.photos.versions.VersionLook
import elea.store.Library
import elea.store.Timeline
import kotlinx.coroutines.delay
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/**
 * One photo or video, as large as fits or, if [isCurrent], as the user enlarged it. [stand] is what there is of it at
 * once, [live] what sets its motion going if it has one, [look] what shows it as it was taken, and [version] what is
 * in its place while somebody looks through its versions.
 */
@Composable
internal fun Page(
    state: ViewerState,
    timeline: Timeline,
    index: Int,
    library: Library,
    labels: Labels,
    online: Boolean,
    stand: () -> Bitmap?,
    playback: Playback?,
    live: LivePhoto?,
    look: OriginalLook?,
    version: VersionLook?,
    isCurrent: Boolean,
    onPlay: () -> Unit,
    modifier: Modifier = Modifier,
    /** Lies over the photo, which is where the function given to it says. */
    over: @Composable (place: () -> Rect) -> Unit,
) {
    val key = timeline.key(index)
    val ratio = timeline.ratio(index)
    val preview by rememberPreview(library, key, timeline.version(index), online)
    val instead = look?.shown ?: version?.picture
    val place = { if (isCurrent) state.place() else Frame(state.room.width, state.room.height, ratio).place(Zoom()) }
    val original =
        if (isCurrent && !timeline.isVideo(index) && version?.takesRoom != true) {
            val wanted by remember(state) {
                derivedStateOf { preview.image.let { it != null && state.width > it.width } }
            }
            // After a change of the file it shows, the one before does until its new preview is there.
            key(timeline.version(index)) {
                val full = rememberFullSize(library, key, wanted, online).value
                FullSizeSays(state, full.note.takeIf { wanted })
                full.image.takeIf { wanted }
            }
        } else {
            null
        }
    val label = labels.tile(timeline, index)
    val toggles = stringResource(R.string.viewer_toggle_controls)
    val plays = stringResource(R.string.viewer_live_play)
    val video = playback.takeIf { timeline.isVideo(index) }
    val looks = stringResource(if (look?.isOn == true) R.string.viewer_original_hide else R.string.viewer_original_show)

    Box(
        modifier.fillMaxSize().semantics {
            contentDescription = label
            role = Role.Image
            onClick(toggles) {
                state.controls = !state.controls
                true
            }
            val motion =
                live?.let {
                    CustomAccessibilityAction(plays) {
                        it.play()
                        true
                    }
                }
            val original =
                look?.takeIf { it.exists }?.let {
                    CustomAccessibilityAction(looks) {
                        it.toggle()
                        true
                    }
                }
            customActions = listOfNotNull(motion, original)
        },
        Alignment.Center,
    ) {
        if (video != null) AndroidEmbeddedExternalSurface(Modifier.aspectRatio(ratio)) { playsOn(video) }
        Spacer(
            Modifier.fillMaxSize().drawPhoto(place) {
                (instead?.asAndroidBitmap() ?: original ?: preview.image ?: stand())
                    .takeUnless { video?.isVisible == true }
            },
        )
        if (live != null && playback != null) LiveSurface(live, playback, ratio, state.room, place)
        when {
            video != null -> Progress(video)
            timeline.isVideo(index) -> PlayButton(onPlay)
            preview.isMissing && stand() == null -> Note(stringResource(R.string.viewer_no_preview))
        }
        over(place)
    }
}

/** Has the bars tell [note] while the photo is shown. */
@Composable
private fun FullSizeSays(
    state: ViewerState,
    note: FullSize.Note?,
) {
    val said = rememberSaid(note)
    DisposableEffect(state, said) {
        state.fullSize = said
        onDispose { state.fullSize = null }
    }
}

/** What to say of [note] now: that it loads only once it takes longer, and what is wrong only for a moment. */
@Composable
internal fun rememberSaid(note: FullSize.Note?): FullSize.Note? {
    val said by produceState<FullSize.Note?>(null, note) {
        value = null
        if (note == FullSize.Note.LOADING) delay(PATIENCE)
        value = note
        if (note != null && note != FullSize.Note.LOADING) {
            delay(TELLS)
            value = null
        }
    }
    return said
}

@Composable
internal fun PlayButton(onPlay: () -> Unit) {
    Surface(
        onPlay,
        Modifier.size(72.dp),
        shape = CircleShape,
        color = MaterialTheme.colorScheme.surfaceContainer.copy(alpha = 0.94f),
        contentColor = MaterialTheme.colorScheme.onSurface,
    ) {
        Box(contentAlignment = Alignment.Center) {
            EleaIcon(R.drawable.lucide_play_filled, stringResource(R.string.video_play), size = 32.dp)
        }
    }
}

@Composable
internal fun Progress(playback: Playback) {
    when (playback.phase) {
        Playback.Phase.READY, Playback.Phase.LOADING -> {
            val waits = playback.isWaiting || playback.phase == Playback.Phase.LOADING
            if (isLate(waits)) CircularProgressIndicator()
        }

        Playback.Phase.PREPARING -> {
            Note(stringResource(R.string.video_preparing))
        }

        Playback.Phase.FAILED -> {
            Plate {
                Text(
                    stringResource(R.string.video_failed),
                    Modifier.weight(1f, fill = false).padding(start = 12.dp),
                    style = MaterialTheme.typography.bodyMedium,
                )
                TextButton(playback::retry) { Text(stringResource(R.string.try_again)) }
            }
        }
    }
}

/** Whether something [waits] longer than most do, which are there before it would be more than a flicker. */
@Composable
internal fun isLate(waits: Boolean): Boolean {
    var late by remember { mutableStateOf(false) }
    LaunchedEffect(waits) {
        late = false
        if (waits) {
            delay(PATIENCE)
            late = true
        }
    }
    return late && waits
}

private val PATIENCE = 500.milliseconds

/** How long is said what is wrong with a photo. */
private val TELLS = 4.seconds

/** Holds what is said within a page. Not of glass, which cannot see the page it lies in. */
@Composable
private fun Plate(content: @Composable RowScope.() -> Unit) {
    Surface(
        Modifier.padding(24.dp),
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainer.copy(alpha = 0.94f),
    ) {
        Row(
            Modifier.heightIn(min = 56.dp).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            content = content,
        )
    }
}

/** Something to say in the middle of a page. */
@Composable
internal fun Note(text: String) {
    Plate {
        Text(
            text,
            Modifier.weight(1f, fill = false).padding(horizontal = 16.dp, vertical = 12.dp),
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}
