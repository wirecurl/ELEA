package elea.android.ui.photos.trim

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.ProgressBarRangeInfo
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.progressBarRangeInfo
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.setProgress
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.photos.Labels
import elea.android.ui.photos.edit.Marks
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/** The handles stand outside of what they keep. */
internal val HandleWidth = 20.dp
internal val StripHeight = 56.dp

/** What a finger or a screen reader finds of a handle. */
private val Reach = 48.dp

private const val SECOND = 1000L

/** What a finger on the strip holds; null as the edge for the place it plays at. */
internal class Grip(
    val edge: Edge?,
    /** How far beside what it holds it came down, in pixels. */
    val beside: Float,
)

/** Where in the video the pixels of the strip are, whose pictures begin at [left] and are so [wide]. */
internal class Scale(
    private val left: Float,
    private val wide: Float,
    private val wholeMs: Long,
) {
    fun xOf(ms: Long): Float = left + wide * ms / wholeMs

    fun msAt(x: Float): Long = ((x - left) / wide * wholeMs).roundToLong().coerceIn(0, wholeMs)

    /**
     * What a finger at [x] takes hold of, with the edges of the part at [start] and [end]. That is the handle next to
     * it, if its middle is within [reach], and else the place.
     */
    fun gripAt(
        x: Float,
        start: Long,
        end: Long,
        handle: Float,
        reach: Float,
    ): Grip {
        val (first, last) = xOf(start) to xOf(end)
        val (toStart, toEnd) = abs(x - (first - handle / 2)) to abs(x - (last + handle / 2))
        return when {
            minOf(toStart, toEnd) > reach -> Grip(null, 0f)
            toStart < toEnd -> Grip(Edge.START, x - first)
            else -> Grip(Edge.END, x - last)
        }
    }
}

/**
 * The whole video from left to right as a [film], with a handle at each end of the part to keep and the [place] it is
 * at, which goes where a finger does. [onMove] hears of an edge, or with null of that place, while a finger moves it,
 * and [onSettle] of the end of that; a screen reader moves them by [onSet].
 */
@Composable
internal fun TrimStrip(
    state: TrimState,
    film: List<ImageBitmap?>,
    count: Int?,
    place: () -> Long,
    labels: Labels,
    onMove: (Edge?, Long) -> Unit,
    onSettle: (Edge?) -> Unit,
    onSet: (Edge?, Long) -> Unit,
    modifier: Modifier = Modifier,
) = BoxWithConstraints(modifier.fillMaxWidth().height(StripHeight)) {
    val whole = state.wholeMs
    val handle = with(LocalDensity.current) { HandleWidth.toPx() }
    val scale = Scale(handle, constraints.maxWidth - 2 * handle, whole)
    val now by rememberUpdatedState(scale)
    val move by rememberUpdatedState(onMove)
    val settle by rememberUpdatedState(onSettle)
    val haptics = LocalHapticFeedback.current
    val marks = remember(whole) { Marks(0.0..whole.toDouble(), every = marksOf(whole).toDouble()) }
    val colours = MaterialTheme.colorScheme
    Canvas(
        Modifier
            .fillMaxSize()
            // At the edges of the screen the system would take a swipe for the way back.
            .systemGestureExclusion()
            .pointerInput(state) {
                awaitEachGesture {
                    val down = awaitFirstDown()
                    down.consume()
                    val part = state.part
                    val grip = now.gripAt(down.position.x, part.startMs, part.endMs, handle, Reach.toPx() / 2)
                    val edge = grip.edge
                    var last = edge?.let(part::at) ?: place()
                    val follow = { x: Float ->
                        move(edge, now.msAt(x - grip.beside))
                        val next = edge?.let(state.part::at) ?: now.msAt(x)
                        marks.tick(last.toDouble(), next.toDouble())?.let(haptics::performHapticFeedback)
                        last = next
                    }
                    if (edge == null) follow(down.position.x)
                    horizontalDrag(down.id) {
                        it.consume()
                        follow(it.position.x)
                    }
                    settle(edge)
                }
            },
    ) {
        val part = state.part
        val room = Rect(handle, 0f, size.width - handle, size.height)
        drawRect(colours.surfaceContainerHighest, room.topLeft, room.size)
        if (count != null) film.forEachIndexed { index, picture -> picture?.let { draw(it, room, index, count) } }
        val (start, end) = scale.xOf(part.startMs) to scale.xOf(part.endMs)
        val veil = colours.background.copy(alpha = 0.7f)
        drawRect(veil, room.topLeft, Size(start - room.left, room.height))
        drawRect(veil, Offset(end, 0f), Size(room.right - end, room.height))
        val line = 3.dp.toPx()
        drawRect(colours.primary, Offset(start, 0f), Size(end - start, line))
        drawRect(colours.primary, Offset(start, size.height - line), Size(end - start, line))
        val at = scale.xOf(place().coerceIn(0, whole))
        drawRect(colours.background, Offset(at - line, 0f), Size(2 * line, size.height))
        drawRect(colours.onBackground, Offset(at - line / 2, 0f), Size(line, size.height))
    }
    // Apart from each other for a screen reader, which goes over them from left to right.
    Slides(stringResource(R.string.trim_place), place(), whole, isFine = false, labels, { onSet(null, it) }) {
        Modifier.fillMaxSize().padding(horizontal = HandleWidth)
    }
    Handle(Edge.START, state, scale, labels) { onSet(Edge.START, it) }
    Handle(Edge.END, state, scale, labels) { onSet(Edge.END, it) }
}

/** After how many milliseconds of a video a finger that moves along it feels something. */
internal fun marksOf(wholeMs: Long): Long =
    when {
        wholeMs <= 60 * SECOND -> SECOND
        wholeMs <= 600 * SECOND -> 10 * SECOND
        else -> 60 * SECOND
    }

/** Fills the place with this [index] of so many in [room] with the middle of the [picture]. */
private fun DrawScope.draw(
    picture: ImageBitmap,
    room: Rect,
    index: Int,
    count: Int,
) {
    val width = room.width / count
    val scale = maxOf(width / picture.width, room.height / picture.height)
    val size = Size(picture.width * scale, picture.height * scale)
    val left = room.left + index * width
    clipRect(left, room.top, left + width, room.bottom) {
        drawImage(
            picture,
            dstOffset =
                IntOffset(
                    (left + (width - size.width) / 2).roundToInt(),
                    (room.top + (room.height - size.height) / 2).roundToInt(),
                ),
            dstSize = IntSize(size.width.roundToInt(), size.height.roundToInt()),
        )
    }
}

@Composable
private fun BoxScope.Handle(
    edge: Edge,
    state: TrimState,
    scale: Scale,
    labels: Labels,
    onSet: (Long) -> Unit,
) {
    val isStart = edge == Edge.START
    val at = scale.xOf(state.part.at(edge)).roundToInt()
    val width = with(LocalDensity.current) { HandleWidth.roundToPx() }
    Box(
        Modifier
            .align(Alignment.CenterStart)
            .offset { IntOffset(if (isStart) at - width else at, 0) }
            .width(HandleWidth)
            .fillMaxHeight()
            .clip(if (isStart) RoundedCornerShape(topStart = 8.dp, bottomStart = 8.dp) else EndShape)
            .background(MaterialTheme.colorScheme.primary),
        Alignment.Center,
    ) {
        val icon = if (isStart) R.drawable.lucide_chevron_left else R.drawable.lucide_chevron_right
        EleaIcon(icon, null, size = 16.dp, tint = MaterialTheme.colorScheme.onPrimary)
    }
    val name = stringResource(if (isStart) R.string.trim_start else R.string.trim_end)
    val reach = with(LocalDensity.current) { Reach.roundToPx() }
    Slides(name, state.part.at(edge), state.wholeMs, isFine = true, labels, onSet) {
        Modifier
            .align(Alignment.CenterStart)
            .offset { IntOffset(if (isStart) at - reach else at, 0) }
            .width(Reach)
            .fillMaxHeight()
    }
}

private val EndShape = RoundedCornerShape(topEnd = 8.dp, bottomEnd = 8.dp)

/**
 * What a screen reader finds as [name] and moves along the video, one that [isFine] by a tenth of a second, and by a
 * whole one with its actions.
 */
@Composable
private fun Slides(
    name: String,
    value: Long,
    whole: Long,
    isFine: Boolean,
    labels: Labels,
    onSet: (Long) -> Unit,
    place: @Composable () -> Modifier,
) {
    val time = labels.exactTime(value)
    val (earlier, later) = stringResource(R.string.trim_earlier) to stringResource(R.string.trim_later)
    val steps = if (isFine) (whole / STEP).toInt() - 1 else 0
    Box(
        place().semantics {
            contentDescription = name
            stateDescription = time
            progressBarRangeInfo =
                ProgressBarRangeInfo(value.toFloat(), 0f..whole.toFloat(), steps.coerceAtLeast(0))
            setProgress {
                onSet(it.roundToLong())
                true
            }
            customActions =
                listOf(earlier to -SECOND, later to SECOND).map { (label, by) ->
                    CustomAccessibilityAction(label) {
                        onSet((value + by).coerceIn(0, whole))
                        true
                    }
                }
        },
    )
}
