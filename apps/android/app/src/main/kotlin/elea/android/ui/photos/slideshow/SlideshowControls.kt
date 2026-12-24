package elea.android.ui.photos.slideshow

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.photos.FloatingBar
import elea.android.ui.photos.Labels
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

private val TIMES = listOf(3.seconds, 5.seconds, 10.seconds, 30.seconds)
private val USUAL_TIME = 5.seconds

private const val SECONDS = "seconds"

private fun Context.slideshowPreferences() = getSharedPreferences("slideshow", Context.MODE_PRIVATE)

/** How long a photo stays, as the user chose it on this phone. */
internal var Context.slideTime: Duration
    get() = TIMES.firstOrNull { it.inWholeSeconds == slideshowPreferences().getLong(SECONDS, 0) } ?: USUAL_TIME
    set(value) = slideshowPreferences().edit { putLong(SECONDS, value.inWholeSeconds) }

/** What floats over the slides while it is [visible]. [onTouch] hears of what is done with it, except to end or pause. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun BoxScope.SlideshowControls(
    show: Slideshow<Bitmap>,
    visible: Boolean,
    labels: Labels,
    time: Duration,
    onTime: (Duration) -> Unit,
    onChooses: (Boolean) -> Unit,
    onToggle: () -> Unit,
    onTouch: () -> Unit,
    onEnd: () -> Unit,
) {
    // Where they are does not depend on whether the system's bars show.
    val insets = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout)
    val floating = Modifier.windowInsetsPadding(insets).padding(12.dp).widthIn(max = 480.dp)
    AnimatedVisibility(
        visible,
        Modifier.align(Alignment.TopCenter).then(floating),
        enter = fadeIn(),
        exit = fadeOut(),
    ) {
        FloatingBar {
            IconAction(R.drawable.lucide_x, stringResource(R.string.slideshow_end), onClick = onEnd)
            Text(
                show.shown?.let { labels.moment(it.timeline.takenAt(it.index)) }.orEmpty(),
                Modifier.weight(1f).padding(end = 16.dp).semantics { heading() },
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleSmall,
            )
        }
    }
    AnimatedVisibility(
        visible,
        Modifier.align(Alignment.BottomCenter).then(floating),
        enter = fadeIn(),
        exit = fadeOut(),
    ) {
        FloatingBar {
            IconAction(
                R.drawable.lucide_chevron_left,
                stringResource(R.string.slideshow_previous),
                enabled = show.canGoBack,
            ) {
                show.previous()
                onTouch()
            }
            if (show.isPaused) {
                IconAction(
                    R.drawable.lucide_play,
                    stringResource(R.string.slideshow_play),
                    enabled = !show.isStuck,
                    onClick = onToggle,
                )
            } else {
                IconAction(
                    R.drawable.lucide_pause,
                    stringResource(R.string.slideshow_pause),
                    enabled = !show.isStuck,
                    onClick = onToggle,
                )
            }
            IconAction(
                R.drawable.lucide_chevron_right,
                stringResource(R.string.slideshow_next),
                enabled = show.canGoOn,
            ) {
                show.next()
                onTouch()
            }
            if (show.shown?.let { it.timeline.isVideo(it.index) } == true) {
                val (icon, label) =
                    if (show.isMuted) {
                        R.drawable.lucide_volume_x to R.string.video_unmute
                    } else {
                        R.drawable.lucide_volume_2 to R.string.video_mute
                    }
                IconAction(icon, stringResource(label)) {
                    show.isMuted = !show.isMuted
                    onTouch()
                }
            }
            TimeChoice(time, labels, onTime, onChooses)
        }
    }
}

/** Lets the user choose how long a photo stays. */
@Composable
private fun TimeChoice(
    current: Duration,
    labels: Labels,
    onChange: (Duration) -> Unit,
    onOpen: (Boolean) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    if (open) {
        DisposableEffect(Unit) {
            onOpen(true)
            onDispose { onOpen(false) }
        }
    }
    val shown = { time: Duration -> labels.count(R.plurals.slideshow_seconds, time.inWholeSeconds.toInt()) }
    Box {
        IconAction(R.drawable.lucide_timer, stringResource(R.string.slideshow_time, shown(current))) { open = true }
        DropdownMenu(open, onDismissRequest = { open = false }, Modifier.selectableGroup()) {
            TIMES.forEach { time ->
                val isCurrent = time == current
                DropdownMenuItem(
                    text = { Text(shown(time)) },
                    onClick = {
                        open = false
                        onChange(time)
                    },
                    Modifier.semantics {
                        role = Role.RadioButton
                        selected = isCurrent
                    },
                    trailingIcon = { if (isCurrent) EleaIcon(R.drawable.lucide_check, null, size = 20.dp) },
                )
            }
        }
    }
}
