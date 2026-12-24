package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.PointMode
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.toSize
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.EleaIcon
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaTheme
import elea.engine.Channel
import elea.engine.Colour
import elea.engine.CurvePoint
import elea.engine.Section
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.sign

private val AreaHeight = 180.dp

/** Room for the points at the ends of a curve. */
private val Margin = 12.dp

/** How close to a point a finger takes hold of it. */
private val Reach = 24.dp

/** How far a screen reader moves a point at once. */
private const val STRIDE = 5.0

/**
 * Curves for all channels together and for each, bent by points that a finger drags. In a list, which it [scrolls], it
 * gets hold of the points only, else of the whole curve.
 */
@Composable
internal fun ToneCurve(
    state: EditorState,
    labels: Labels,
    scrolls: Boolean,
    modifier: Modifier = Modifier,
) {
    var channel by rememberSaveable { mutableStateOf(Channel.ALL) }
    var chosen by rememberSaveable { mutableIntStateOf(0) }
    val points = remember(state.colour, channel) { state.colour.curve(channel) }
    // An undo can take the chosen one away.
    val current = chosen.coerceAtMost(points.lastIndex)
    Column(modifier, Arrangement.spacedBy(4.dp)) {
        val choices = Channel.entries.map { Choice(it, stringResource(it.label)) }
        val onChannel = { it: Channel ->
            channel = it
            chosen = 0
        }
        SectionChooser(state, Section.CURVES, choices, channel, onChannel)
        Area(state, channel, points, current, onChoose = { chosen = it }, labels, scrolls)
        Row(Modifier.padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
            Column(Modifier.weight(1f)) {
                Text(
                    points[current].told(labels),
                    style = MaterialTheme.typography.labelMedium.copy(fontFeatureSettings = "tnum"),
                )
                Text(
                    stringResource(R.string.edit_curve_hint),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            val split = remember(state.colour, channel) { state.colour.withCurveSplit(channel) }
            IconButton(
                onClick = {
                    split?.let {
                        chosen = it.curve(channel).addedTo(points)
                        state.change(it)
                    }
                },
                enabled = split != null,
            ) { EleaIcon(R.drawable.lucide_plus, stringResource(R.string.edit_curve_add)) }
            IconButton(
                onClick = {
                    state.change(state.colour.withoutPoint(channel, current))
                    chosen = current - 1
                },
                enabled = current in 1..<points.lastIndex,
            ) { EleaIcon(R.drawable.lucide_minus, stringResource(R.string.edit_curve_remove)) }
        }
    }
}

/** The index of the point these have more than there were [before]. */
private fun List<CurvePoint>.addedTo(before: List<CurvePoint>) = indexOfFirst { it !in before }

/** Where the values of a curve are in an area of this [size]. */
internal class CurvePlace(
    private val size: Size,
    private val margin: Float,
) {
    private val room = Size(size.width - 2 * margin, size.height - 2 * margin)

    fun of(point: CurvePoint) =
        Offset(
            margin + (point.x / CurvePoint.END).toFloat() * room.width,
            size.height - margin - (point.y / CurvePoint.END).toFloat() * room.height,
        )

    fun pointAt(place: Offset) =
        CurvePoint(
            (place.x - margin) / room.width * CurvePoint.END,
            (size.height - margin - place.y) / room.height * CurvePoint.END,
        )

    /** The index of the one of the [points] that is closest to a [place]; null when none is within [reach]. */
    fun nearest(
        points: List<CurvePoint>,
        place: Offset,
        reach: Float,
    ): Int? =
        points.indices
            .minByOrNull { (of(points[it]) - place).getDistance() }
            ?.takeIf { (of(points[it]) - place).getDistance() <= reach }

    /** How a finger at a [place] changes the [curve] of this [channel] and which of its points it holds then. */
    fun heldAt(
        place: Offset,
        curve: Colour,
        channel: Channel,
        reach: Float,
    ): Held? {
        val points = curve.curve(channel)
        nearest(points, place, reach)?.let { return Held(curve, it) }
        return curve.withPoint(channel, pointAt(place))?.let { Held(it, it.curve(channel).addedTo(points)) }
    }
}

/** On which side a finger is ahead of the point it drags: 1 for right or up, -1 for left or down, else 0. */
internal data class Stop(
    val across: Int = 0,
    val up: Int = 0,
) {
    /** Whether the point did not touch there [before]. */
    fun isNewSince(before: Stop): Boolean = (across != 0 && across != before.across) || (up != 0 && up != before.up)

    companion object {
        /** What keeps a point at [now] that was to go to [wanted]: the end of the curve or the point next to it. */
        fun of(
            wanted: CurvePoint,
            now: CurvePoint,
        ): Stop {
            // Points are at whole numbers.
            fun side(way: Double) = if (abs(way) > 0.5) way.sign.toInt() else 0
            return Stop(side(wanted.x - now.x), side(wanted.y - now.y))
        }
    }
}

/** The point at this [index] of a curve, which may be new in this [colour]. */
internal class Held(
    val colour: Colour,
    val index: Int,
)

@Composable
private fun Area(
    state: EditorState,
    channel: Channel,
    points: List<CurvePoint>,
    chosen: Int,
    onChoose: (Int) -> Unit,
    labels: Labels,
    scrolls: Boolean,
) = BoxWithConstraints(
    Modifier
        .fillMaxWidth()
        .padding(horizontal = 16.dp)
        .height(AreaHeight)
        .clip(MaterialTheme.shapes.medium)
        .background(MaterialTheme.colorScheme.surfaceVariant)
        .systemGestureExclusion(),
) {
    val color = channel.color()
    val grid = MaterialTheme.colorScheme.outlineVariant
    val ground = MaterialTheme.colorScheme.surface
    val line = remember(state.colour, channel) { state.colour.curveLine(channel) }
    val haptics = LocalHapticFeedback.current
    val touches =
        Modifier.pointerInput(state, channel, scrolls, haptics) {
            bend(state, channel, scrolls, onChoose) { haptics.performHapticFeedback(HapticFeedbackType.SegmentTick) }
        }
    Canvas(Modifier.fillMaxSize().then(touches)) {
        val place = CurvePlace(size, Margin.toPx())
        drawGrid(place, grid)
        // Lines between each point and the next.
        drawPoints(line.map(place::of), PointMode.Polygon, color, 2.dp.toPx(), StrokeCap.Round)
        points.forEachIndexed { index, point ->
            val radius = (if (index == chosen) 8.dp else 6.dp).toPx()
            drawCircle(ground, radius + 2.dp.toPx(), place.of(point))
            drawCircle(color, radius, place.of(point))
        }
    }
    val place =
        with(LocalDensity.current) { CurvePlace(Size(maxWidth.toPx(), maxHeight.toPx()), Margin.toPx()) }
    points.forEachIndexed { index, point ->
        PointForScreenReader(state, channel, index, point, point.told(labels), place.of(point))
    }
}

@Composable
private fun CurvePoint.told(labels: Labels) =
    stringResource(R.string.edit_curve_position, labels.number(x.roundToInt()), labels.number(y.roundToInt()))

private fun DrawScope.drawGrid(
    place: CurvePlace,
    color: Color,
) {
    val end = CurvePoint.END
    for (quarter in 0..4) {
        val at = end * quarter / 4
        drawLine(color, place.of(CurvePoint(at, 0.0)), place.of(CurvePoint(at, end)))
        drawLine(color, place.of(CurvePoint(0.0, at)), place.of(CurvePoint(end, at)))
    }
    drawLine(color, place.of(CurvePoint(0.0, 0.0)), place.of(CurvePoint(end, end)))
}

/**
 * Drags the point under the finger or, unless that [scrolls], the piece of the curve. A tap sets a point anywhere, and a
 * second one takes it away. Any other drag is left to whatever scrolls. [onTick] is what a finger feels: a point more or
 * less, or one that goes no further.
 */
private suspend fun PointerInputScope.bend(
    state: EditorState,
    channel: Channel,
    scrolls: Boolean,
    onChoose: (Int) -> Unit,
    onTick: () -> Unit,
) = awaitEachGesture {
    val place = CurvePlace(size.toSize(), Margin.toPx())
    var down: PointerInputChange? = awaitFirstDown()
    while (down != null) down = press(down, place, state, channel, scrolls, onChoose, onTick)
}

/** What begins with [down]; what a next one began that belongs to another point. */
private suspend fun AwaitPointerEventScope.press(
    down: PointerInputChange,
    place: CurvePlace,
    state: EditorState,
    channel: Channel,
    scrolls: Boolean,
    onChoose: (Int) -> Unit,
    onTick: () -> Unit,
): PointerInputChange? {
    val reach = Reach.toPx()
    val holds = if (scrolls) state.colour.curve(channel) else state.colour.curveLine(channel)
    if (place.nearest(holds, down.position, reach) == null) {
        val up = waitForUpOrCancellation() ?: return null
        if ((up.position - down.position).getDistance() > viewConfiguration.touchSlop) return null
    }
    down.consume()
    val held = place.heldAt(down.position, state.colour, channel, reach) ?: return null
    val index = held.index
    state.begin()
    try {
        if (held.colour != state.colour) onTick()
        state.show(held.colour)
        onChoose(index)
        val moved = awaitTouchSlopOrCancellation(down.id) { change, _ -> change.consume() }
        if (moved != null) {
            var stop = Stop()
            follow(moved, place.of(state.colour.curve(channel)[index])) {
                val wanted = place.pointAt(it)
                state.show(state.colour.withPointMoved(channel, index, wanted))
                val next = Stop.of(wanted, state.colour.curve(channel)[index])
                if (next.isNewSince(stop)) onTick()
                stop = next
            }
            return null
        }
        val next = withTimeoutOrNull(viewConfiguration.doubleTapTimeoutMillis) { awaitFirstDown() } ?: return null
        if (place.nearest(state.colour.curve(channel), next.position, reach) != index) return next
        next.consume()
        val without = state.colour.withoutPoint(channel, index)
        if (without != state.colour) {
            onTick()
            state.show(without)
            onChoose(index - 1)
        }
        return null
    } finally {
        state.end()
    }
}

/** Moves what is at [from] as far as the finger goes from here on, so that it does not jump below it. */
private suspend fun AwaitPointerEventScope.follow(
    finger: PointerInputChange,
    from: Offset,
    onMove: (Offset) -> Unit,
) {
    val away = from - finger.position
    drag(finger.id) {
        it.consume()
        onMove(it.position + away)
    }
}

/** A screen reader finds each point where it is and moves it in steps. */
@Composable
private fun PointForScreenReader(
    state: EditorState,
    channel: Channel,
    index: Int,
    point: CurvePoint,
    told: String,
    place: Offset,
) {
    val name = stringResource(R.string.edit_curve_point, index + 1)
    val steps =
        listOf(
            R.string.edit_curve_raise to CurvePoint(point.x, point.y + STRIDE),
            R.string.edit_curve_lower to CurvePoint(point.x, point.y - STRIDE),
            R.string.edit_curve_left to CurvePoint(point.x - STRIDE, point.y),
            R.string.edit_curve_right to CurvePoint(point.x + STRIDE, point.y),
        ).map { (label, to) ->
            CustomAccessibilityAction(stringResource(label)) {
                state.change(state.colour.withPointMoved(channel, index, to))
                true
            }
        }
    val removes =
        CustomAccessibilityAction(stringResource(R.string.edit_curve_remove)) {
            state.change(state.colour.withoutPoint(channel, index))
            true
        }
    val isEnd = index == 0 || index == state.colour.curve(channel).lastIndex
    Spacer(
        Modifier
            .offset { (place - Offset(Reach.toPx(), Reach.toPx())).run { IntOffset(x.roundToInt(), y.roundToInt()) } }
            .size(Reach * 2)
            .semantics {
                contentDescription = name
                stateDescription = told
                customActions = if (isEnd) steps else steps + removes
            },
    )
}

@Composable
private fun Channel.color(): Color =
    when (this) {
        Channel.ALL -> MaterialTheme.colorScheme.onSurface
        Channel.RED -> EleaTheme.colors.redChannel
        Channel.GREEN -> EleaTheme.colors.greenChannel
        Channel.BLUE -> EleaTheme.colors.blueChannel
    }

private val Channel.label: Int
    @StringRes
    get() =
        when (this) {
            Channel.ALL -> R.string.edit_curve_master
            Channel.RED -> R.string.edit_curve_red
            Channel.GREEN -> R.string.edit_curve_green
            Channel.BLUE -> R.string.edit_curve_blue
        }
