package elea.android.ui.photos

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.store.Month
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filterNotNull
import kotlin.math.roundToInt

/** A year's label along the scrubber, [offset] pixels down, beside the newest of its months. */
internal data class YearMark(
    val year: Int,
    val offset: Float,
)

/**
 * The years to label along a scrubber [height] pixels tall, each where its newest month is according to [progressOf].
 * A year whose label would come closer than [gap] to the one above it is left out.
 */
internal fun yearMarks(
    months: List<Month>,
    progressOf: (Int) -> Float,
    height: Float,
    gap: Float,
): List<YearMark> {
    val marks = ArrayList<YearMark>()
    months.forEachIndexed { index, month ->
        val year = month.month.year
        if (index > 0 && months[index - 1].month.year == year) return@forEachIndexed
        val offset = progressOf(index) * height
        if (marks.isEmpty() || offset - marks.last().offset >= gap) marks += YearMark(year, offset)
    }
    return marks
}

private val THUMB = 48.dp

/**
 * A handle at the edge that shows how far down the timeline is, while it moves. Dragging it goes through the years
 * and names the month.
 */
@Composable
internal fun Scrubber(
    state: GridState,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    var dragging by remember { mutableStateOf(false) }
    var moving by remember { mutableStateOf(false) }
    val spoken = accessibilityServiceRuns()
    LaunchedEffect(state) {
        snapshotFlow { state.progress }.drop(1).collectLatest {
            moving = true
            delay(LINGER_MS)
            moving = false
        }
    }
    val scrolls = state.canScrollForward || state.canScrollBackward
    AnimatedVisibility(scrolls && (dragging || moving || spoken), modifier, enter = fadeIn(), exit = fadeOut()) {
        BoxWithConstraints(Modifier.fillMaxHeight(), contentAlignment = Alignment.TopEnd) {
            val track = with(LocalDensity.current) { constraints.maxHeight - THUMB.toPx() }.coerceAtLeast(1f)
            Years(state, dragging, track)
            Thumb(state, labels, track, dragging) { dragging = it }
        }
    }
}

@Composable
private fun Years(
    state: GridState,
    shown: Boolean,
    track: Float,
) {
    val alpha by animateFloatAsState(if (shown) 1f else 0f)
    val timeline = state.timeline ?: return
    if (alpha == 0f) return
    val gap = with(LocalDensity.current) { 28.dp.toPx() }
    val marks =
        remember(timeline, state.level, track, gap) { yearMarks(timeline.months, state::progressOf, track, gap) }
    Box(Modifier.graphicsLayer { this.alpha = alpha }.padding(end = 24.dp).clearAndSetSemantics {}) {
        marks.forEach { mark ->
            Box(
                Modifier.align(Alignment.TopEnd).offset { IntOffset(0, mark.offset.roundToInt()) }.size(56.dp, THUMB),
                Alignment.CenterEnd,
            ) {
                Surface(shape = CircleShape, color = MaterialTheme.colorScheme.surfaceContainer) {
                    Text(
                        mark.year.toString(),
                        Modifier.padding(horizontal = 8.dp, vertical = 2.dp),
                        style = MaterialTheme.typography.labelMedium,
                    )
                }
            }
        }
    }
}

@Composable
private fun Thumb(
    state: GridState,
    labels: Labels,
    track: Float,
    dragging: Boolean,
    onDrag: (Boolean) -> Unit,
) {
    val haptics = LocalHapticFeedback.current
    var at by remember { mutableFloatStateOf(0f) }
    val name = stringResource(R.string.timeline_scrubber)
    val drag =
        rememberDraggableState { delta ->
            at = (at + delta).coerceIn(0f, track)
            state.jumpTo(at / track)
        }
    val month = state.month?.let { state.timeline?.months?.getOrNull(it) }
    val title = month?.let { labels.month(it.month) }.orEmpty()
    if (dragging) {
        LaunchedEffect(state) {
            snapshotFlow { state.month }.filterNotNull().drop(1).collectLatest {
                haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
            }
        }
    }
    Box(Modifier.offset { IntOffset(0, (state.progress * track).roundToInt()) }, Alignment.CenterEnd) {
        if (dragging) {
            Surface(
                Modifier.padding(end = 92.dp).clearAndSetSemantics {},
                shape = CircleShape,
                color = MaterialTheme.colorScheme.onBackground,
                contentColor = MaterialTheme.colorScheme.background,
            ) {
                Text(
                    title,
                    Modifier.padding(horizontal = 16.dp, vertical = 8.dp),
                    style = MaterialTheme.typography.titleSmall,
                )
            }
        }
        Box(
            Modifier
                .size(THUMB)
                .draggable(
                    drag,
                    Orientation.Vertical,
                    onDragStarted = {
                        at = state.progress * track
                        onDrag(true)
                    },
                    onDragStopped = { onDrag(false) },
                ).semantics {
                    contentDescription = name
                    stateDescription = title
                    progressBarRangeInfo = ProgressBarRangeInfo(state.progress, 0f..1f)
                    setProgress {
                        state.jumpTo(it)
                        true
                    }
                }.wrapContentSize(Alignment.CenterEnd)
                .padding(end = 4.dp),
        ) {
            Spacer(
                Modifier
                    .size(if (dragging) 7.dp else 5.dp, 40.dp)
                    .background(MaterialTheme.colorScheme.onSurface.copy(alpha = 0.7f), CircleShape),
            )
        }
    }
}

/** How long the handle stays once nothing moves. */
private const val LINGER_MS = 1_200L
