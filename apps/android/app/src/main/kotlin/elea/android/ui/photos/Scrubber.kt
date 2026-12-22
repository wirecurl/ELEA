package elea.android.ui.photos

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.core.animateDpAsState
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
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.wrapContentSize
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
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
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.theme.EleaTheme
import elea.android.ui.theme.Motion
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

/** The room a finger has around the tick. */
private val TOUCH = 48.dp

/**
 * The years down the side of the photos, each as far down as its photos are, and a tick with the month where the
 * timeline is. They show when it opens and while it moves. Dragging the tick goes through the months.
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
    val scrolls = state.canScrollForward || state.canScrollBackward
    LaunchedEffect(state, scrolls) {
        snapshotFlow { state.progress }.collectLatest {
            moving = true
            delay(LINGER_MS)
            moving = false
        }
    }
    AnimatedVisibility(scrolls && (dragging || moving || spoken), modifier, enter = fadeIn(), exit = fadeOut()) {
        BoxWithConstraints(Modifier.fillMaxHeight(), contentAlignment = Alignment.TopEnd) {
            val track = with(LocalDensity.current) { constraints.maxHeight - TOUCH.toPx() }.coerceAtLeast(1f)
            // For a screen reader the tick stays; what covers the photos goes.
            val alpha = animateFloatAsState(if (dragging || moving) 1f else 0f)
            Years(state, track, alpha)
            Tick(state, labels, track, alpha, dragging) { dragging = it }
        }
    }
}

@Composable
private fun Years(
    state: GridState,
    track: Float,
    alpha: State<Float>,
) {
    val timeline = state.timeline ?: return
    val style = MaterialTheme.typography.labelMedium
    val gap = with(LocalDensity.current) { style.lineHeight.toPx() + 4.dp.toPx() }
    val marks =
        remember(timeline, state.level, track, gap) { yearMarks(timeline.months, state::progressOf, track, gap) }
    Box(
        // As tall as the track, or fading would cut off what lies below the first year.
        Modifier
            .fillMaxHeight()
            .graphicsLayer { this.alpha = alpha.value }
            .padding(end = 24.dp)
            .clearAndSetSemantics {},
    ) {
        marks.forEach { mark ->
            Box(
                Modifier.align(Alignment.TopEnd).offset { IntOffset(0, mark.offset.roundToInt()) }.height(TOUCH),
                Alignment.CenterEnd,
            ) {
                // Not a Surface, which would keep a finger that begins on it from scrolling the photos.
                Text(
                    mark.year.toString(),
                    Modifier
                        .background(EleaTheme.colors.frosted, CircleShape)
                        .padding(horizontal = 6.dp, vertical = 1.dp),
                    color = MaterialTheme.colorScheme.onBackground,
                    maxLines = 1,
                    style = style,
                )
            }
        }
    }
}

@Composable
private fun Tick(
    state: GridState,
    labels: Labels,
    track: Float,
    alpha: State<Float>,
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
    val colours = MaterialTheme.colorScheme
    if (dragging) {
        LaunchedEffect(state) {
            snapshotFlow { state.month }.filterNotNull().drop(1).collectLatest {
                haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
            }
        }
    }
    Box(Modifier.offset { IntOffset(0, (state.progress * track).roundToInt()) }, Alignment.CenterEnd) {
        // Beside the finger, not under it.
        val end by animateDpAsState(if (dragging) 72.dp else 27.dp, Motion.control())
        Text(
            title,
            Modifier
                .padding(end = end)
                .graphicsLayer { this.alpha = alpha.value }
                .background(colours.onBackground, CircleShape)
                .padding(horizontal = 10.dp, vertical = 5.dp)
                .clearAndSetSemantics {},
            color = colours.background,
            maxLines = 1,
            style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold),
        )
        Box(
            Modifier
                .size(TOUCH)
                // Going back begins at the same edge.
                .systemGestureExclusion()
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
                .padding(end = 16.dp),
        ) {
            Spacer(Modifier.size(3.dp, 22.dp).background(colours.onBackground, CircleShape))
        }
    }
}

/** How long the scrubber stays once nothing moves, for a finger to reach it. */
private const val LINGER_MS = 1_500L
