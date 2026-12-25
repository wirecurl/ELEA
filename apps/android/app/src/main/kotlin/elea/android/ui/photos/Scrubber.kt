package elea.android.ui.photos

import android.os.SystemClock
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
import androidx.compose.ui.graphics.TransformOrigin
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
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.lerp
import elea.android.R
import elea.android.ui.theme.EleaTheme
import elea.android.ui.theme.Motion
import elea.store.Month
import elea.store.PlacedBy
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filterNotNull
import kotlin.math.abs
import kotlin.math.roundToInt

/** A year's label along the scrubber, [offset] pixels down, beside the first of its months. */
internal data class YearMark(
    val year: Int,
    val offset: Float,
)

/**
 * The years to label along a scrubber [height] pixels tall, each where its first month is according to [progressOf].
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

/** Tells scrolling far from looking at photos one after the other, by the speed over a moment. */
internal class Pace {
    private var from = 0
    private var since = 0L
    private var last = Long.MIN_VALUE / 2

    /** Whether the content, now [offset] pixels down, went by faster than [FAR] windows of [height] a second. */
    fun isFar(
        offset: Int,
        height: Int,
        millis: Long,
    ): Boolean {
        val rested = millis - last > REST_MS
        last = millis
        val passed = millis - since
        if (!rested && passed < MOMENT_MS) return false
        val far = !rested && abs(offset - from) * 1000f / passed > FAR * height
        from = offset
        since = millis
        return far
    }

    private companion object {
        const val FAR = 2.5f

        /** Single steps of a finger say little, as two may come right after each other. */
        const val MOMENT_MS = 100L

        /** After this long without a step the next one begins another movement. */
        const val REST_MS = 100L
    }
}

/** The room a finger has around the tick. */
private val TOUCH = DpSize(48.dp, 72.dp)

/**
 * The years down the side of the photos, each as far down as its photos are, and a tick with the month where the
 * timeline is. While the photos move there is only the tick. The years and the month come when the user goes far:
 * scrolls fast, or puts a finger on the tick, which then goes through the months.
 */
@Composable
internal fun Scrubber(
    state: GridState,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    var dragging by remember { mutableStateOf(false) }
    var moving by remember { mutableStateOf(false) }
    var far by remember { mutableStateOf(false) }
    val spoken = accessibilityServiceRuns()
    val scrolls = state.canScrollForward || state.canScrollBackward
    LaunchedEffect(state, scrolls) {
        val pace = Pace()
        snapshotFlow { state.offset }.collectLatest { offset ->
            // Zooming moves the content as well.
            val scrolled = pace.isFar(offset, state.viewport.height, SystemClock.uptimeMillis())
            if (scrolled && state.isScrollInProgress) far = true
            moving = true
            delay(LINGER_MS)
            moving = false
            far = false
        }
    }
    AnimatedVisibility(scrolls && (dragging || moving || spoken), modifier, enter = fadeIn(), exit = fadeOut()) {
        BoxWithConstraints(Modifier.fillMaxHeight(), contentAlignment = Alignment.TopEnd) {
            val track = with(LocalDensity.current) { constraints.maxHeight - TOUCH.height.toPx() }.coerceAtLeast(1f)
            val alpha = animateFloatAsState(if (dragging || far) 1f else 0f, Motion.control())
            Years(state, track, alpha)
            Tick(state, labels, track, alpha, dragging) {
                dragging = it
                // The years stay for a while after the finger has left.
                far = true
            }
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
            .padding(end = 14.dp)
            .clearAndSetSemantics {},
    ) {
        marks.forEach { mark ->
            Box(
                Modifier.align(Alignment.TopEnd).offset { IntOffset(0, mark.offset.roundToInt()) }.height(TOUCH.height),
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
    val title = month?.let { labels.month(it.month, state.timeline?.placedBy ?: PlacedBy.TAKEN) }.orEmpty()
    val colours = MaterialTheme.colorScheme
    if (dragging) {
        LaunchedEffect(state) {
            snapshotFlow { state.month }.filterNotNull().drop(1).collectLatest {
                haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
            }
        }
    }
    Box(Modifier.offset { IntOffset(0, (state.progress * track).roundToInt()) }, Alignment.CenterEnd) {
        val held by animateFloatAsState(if (dragging) 1f else 0f, Motion.lift())
        Text(
            title,
            Modifier
                .graphicsLayer {
                    this.alpha = alpha.value
                    // Beside the finger, not under it.
                    translationX = -lerp(17.dp, 72.dp, held).toPx()
                    transformOrigin = TransformOrigin(1f, 0.5f)
                    // Large text needs less of it, and has no room for more.
                    scaleX = 1 + 0.3f * held / fontScale
                    scaleY = scaleX
                    shadowElevation = (8.dp * held.coerceIn(0f, 1f)).toPx()
                    shape = CircleShape
                }.background(colours.onBackground, CircleShape)
                .padding(horizontal = lerp(10.dp, 12.dp, held), vertical = lerp(5.dp, 7.dp, held))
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
                    // It answers to the touch, not only once the finger has moved.
                    startDragImmediately = true,
                    onDragStarted = {
                        haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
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
                .padding(end = 6.dp),
        ) {
            Spacer(
                Modifier
                    .size(3.dp, 22.dp)
                    .graphicsLayer {
                        transformOrigin = TransformOrigin(1f, 0.5f)
                        scaleX = 1 + held
                        scaleY = 1 + 0.5f * held
                    }.background(colours.onBackground, CircleShape),
            )
        }
    }
}

/** How long the scrubber stays once nothing moves, for a finger to reach it. */
private const val LINGER_MS = 1_500L
