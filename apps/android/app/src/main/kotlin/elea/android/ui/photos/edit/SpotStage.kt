package elea.android.ui.photos.edit

import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaTheme
import elea.core.Place
import elea.engine.SpotMark
import kotlin.math.roundToInt

private val Dot = 5.dp

/** The handle of a source, which is smaller where it would hide what that shows. */
private val Handles = 4.dp..9.dp

/** The tip of the arrow from there to the spot, and what there has to be of the rest for it to show. */
private val Tip = 5.dp
private val Shaft = 8.dp

/** What a stroke covers, which is still to be seen under it. */
private const val TRAIL = 0.4f

/** How far marks fade while something is being looked for, and how long that takes, in milliseconds. */
private const val FADED = 0.5f
private const val PULSE = 700

/** Half of the loupe, how far its middle is from the finger, and how much larger it shows the photo. */
private val Loupe = 52.dp
private val LoupeGap = 96.dp
private const val ENLARGES = 2f

/** Shows over the photo of a [PhotoStage] where the spots are, what the chosen one shows, and what a finger covers. */
@Composable
internal fun SpotStage(
    state: EditorState,
    tool: SpotTool,
    darkroom: Darkroom,
    zoom: StageZoom,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    val colours = EleaTheme.colors
    val pen = remember(colours) { Pen(colours.mark, colours.markEdge) }
    val pulse = pulseWhile(tool.isSearching)
    Box(modifier.clipToBounds()) {
        Canvas(Modifier.fillMaxSize()) {
            if (state.compares || state.room.isEmpty) return@Canvas
            val placement = zoom.placementOf(state)
            drawSpots(state, tool, placement, pen, pulse.value)
            tool.finger?.let { finger ->
                drawLoupe(state, darkroom, finger, placement, pen) { map, middle -> drawAims(tool, map, middle, pen) }
            }
        }
        if (tool.hasMarks && !tool.isSizing && !state.compares) SpotsForReaders(state, tool, zoom, labels)
    }
}

/** Shows what is under a [finger] larger, and what [draw] puts over that around its middle. */
internal fun DrawScope.drawLoupe(
    state: EditorState,
    darkroom: Darkroom,
    finger: Offset,
    placement: Placement,
    pen: Pen,
    draw: DrawScope.(StageMap, Offset) -> Unit,
) {
    val middle = loupeAt(finger, size, Loupe.toPx(), LoupeGap.toPx())
    val near = Placement(placement.scale * ENLARGES, middle - (finger - placement.origin) * ENLARGES)
    clipPath(Path().apply { addOval(Rect(middle, Loupe.toPx())) }) {
        drawRect(pen.edge)
        val crop = near.rectOf(state.draft.crop)
        clipRect(crop.left, crop.top, crop.right, crop.bottom) {
            darkroom.shown?.let { drawEdit(state.draft, state.colour, near, state.swing, it, null) }
        }
        draw(StageMap(state.draft, near), middle)
    }
    drawRing(middle, Loupe.toPx(), pen)
}

/** Where the middle of a loupe of this [radius] is, [gap] above the [finger], or beside it where that has no room. */
internal fun loupeAt(
    finger: Offset,
    stage: Size,
    radius: Float,
    gap: Float,
): Offset {
    val top = finger.y - gap
    if (top >= radius) return Offset(finger.x.coerceIn(radius, maxOf(stage.width - radius, radius)), top)
    val left = finger.x - gap
    return Offset(if (left >= radius) left else finger.x + gap, finger.y.coerceAtLeast(radius))
}

/** How well marks are to be seen, which comes and goes while something [is on its way][isOn]. */
@Composable
internal fun pulseWhile(isOn: Boolean): State<Float> {
    if (!isOn) return remember { mutableFloatStateOf(1f) }
    val turns = infiniteRepeatable<Float>(tween(PULSE), RepeatMode.Reverse)
    return rememberInfiniteTransition(label = "searches").animateFloat(1f, FADED, turns, label = "marks")
}

private fun DrawScope.drawSpots(
    state: EditorState,
    tool: SpotTool,
    placement: Placement,
    pen: Pen,
    pulse: Float,
) {
    val map = StageMap(state.draft, placement)
    val crop = placement.rectOf(state.draft.crop)
    clipRect(crop.left, crop.top, crop.right, crop.bottom) {
        tool.awaited.forEach { stroke ->
            drawTrail(stroke.points, stroke.radius, map, pen, pulse)
            drawOutline(stroke, map, pen, alpha = pulse)
        }
        if (tool.drawn.isNotEmpty()) drawTrail(tool.drawn, tool.radius, map, pen)
        if (!tool.hasMarks) return@clipRect
        if (!tool.isSizing) {
            tool.marks.forEachIndexed { index, mark ->
                if (mark != null && index != tool.index) drawHandle(map.pointOf(mark.place), Dot, pen)
            }
            tool.sourceOutlines.forEach { drawOutline(it, map, pen, isDashed = true) }
        }
        tool.outline?.let { drawOutline(it, map, pen, alpha = if (tool.isChanging) pulse else 1f) }
        val mark = tool.sourceMark
        if (mark != null && !tool.isSizing) drawSource(mark, tool.radius, map, pen)
    }
    // How large the next one is.
    if (tool.isSizing && tool.spot == null) {
        drawRing(crop.center, (tool.radius * map.longAt(crop.center)).toFloat(), pen)
    }
}

/** Lines around what the finger aims at, whose inner side is where that ends: they cover nothing of the smallest. */
private fun DrawScope.drawAims(
    tool: SpotTool,
    map: StageMap,
    middle: Offset,
    pen: Pen,
) {
    val long = map.longAt(middle)
    val radius = tool.radius + PenWidth.toPx() / 2 / long
    tool.aims.forEach { points ->
        // The outline of a dot has corners that show at this size.
        val dot = points.singleOrNull()
        if (dot != null) {
            drawRing(map.pointOf(dot), (radius * long).toFloat(), pen)
        } else {
            drawOutline(SpotOutline(points, radius), map, pen)
        }
    }
}

private fun DrawScope.drawTrail(
    points: List<Place>,
    radius: Double,
    map: StageMap,
    pen: Pen,
    alpha: Float = 1f,
) {
    val way = points.map(map::pointOf)
    val width = (2 * radius * map.longAt(way.first())).toFloat()
    val colour = pen.colour.copy(alpha = TRAIL * alpha)
    if (way.distinct().size == 1) return drawCircle(colour, width / 2, way.first())
    drawPath(lineThrough(way), colour, style = Stroke(width, cap = StrokeCap.Round, join = StrokeJoin.Round))
}

private fun DrawScope.drawOutline(
    around: SpotOutline,
    map: StageMap,
    pen: Pen,
    isDashed: Boolean = false,
    alpha: Float = 1f,
) = around.lines.forEach { line ->
    drawLine(lineThrough(line.map(map::pointOf), isClosed = true), isDashed, pen.faded(alpha))
}

/** What the chosen spot is dragged by to show something else, and from there an arrow to the spot. */
private fun DrawScope.drawSource(
    mark: SpotMark,
    radius: Double,
    map: StageMap,
    pen: Pen,
) {
    val (from, to) = map.pointOf(mark.source) to map.pointOf(mark.place)
    val reach = (radius * map.longAt(to)).toFloat()
    val handle = (reach / 2).toDp().coerceIn(Handles)
    val length = (to - from).getDistance()
    val begin = (handle + 3.dp).toPx()
    val end = length - reach
    if (end - begin >= Shaft.toPx()) {
        val way = (to - from) / length
        val (tip, back) = from + way * end to way * Tip.toPx()
        val aside = Offset(-back.y, back.x)
        drawLine(lineThrough(listOf(from + way * begin, tip)), isDashed = false, pen)
        drawLine(lineThrough(listOf(tip - back + aside, tip, tip - back - aside)), isDashed = false, pen)
    }
    drawHandle(from, handle, pen)
}

/** The spots for a screen reader, which chooses and deletes them and moves what the chosen one shows by its actions. */
@Composable
private fun SpotsForReaders(
    state: EditorState,
    tool: SpotTool,
    zoom: StageZoom,
    labels: Labels,
) {
    val delete = stringResource(R.string.edit_spot_delete)
    // One for all, as there may be a hundred.
    val map = remember(state, zoom) { derivedStateOf { StageMap(state.draft, zoom.placementOf(state)) } }
    tool.marks.forEachIndexed { index, mark ->
        if (mark == null) return@forEachIndexed
        val name = stringResource(R.string.edit_spot_name, labels.number(index + 1))
        Box(
            Modifier.at(map, mark.place).semantics {
                contentDescription = name
                selected = index == tool.index
                onClick {
                    tool.choose(index)
                    true
                }
                customActions =
                    listOf(
                        CustomAccessibilityAction(delete) {
                            tool.delete(index)
                            true
                        },
                    )
            },
        )
    }
    val source = tool.sourceMark?.source ?: return
    val frame = state.draft.frame
    val at = StageMap(state.draft, Placement(1f, Offset.Zero)).pointOf(source)
    val across = labels.number((at.x / frame.width * 100).roundToInt())
    val down = labels.number((at.y / frame.height * 100).roundToInt())
    val name = stringResource(R.string.edit_spot_source)
    val told = stringResource(R.string.edit_mask_place, across, down)
    val ways =
        WAYS.map { (text, way) ->
            CustomAccessibilityAction(stringResource(text)) {
                tool.nudge(way)
                true
            }
        }
    Box(
        Modifier.at(map, source).semantics {
            contentDescription = name
            stateDescription = told
            customActions = ways
        },
    )
}

/** Around where a [place] of the photo shows. */
internal fun Modifier.at(
    map: State<StageMap>,
    place: Place,
) = offset {
    val middle = map.value.pointOf(place)
    val half = Target.toPx() / 2
    IntOffset((middle.x - half).roundToInt(), (middle.y - half).roundToInt())
}.size(Target)
