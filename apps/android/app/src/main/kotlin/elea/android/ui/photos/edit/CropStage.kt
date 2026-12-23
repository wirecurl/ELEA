package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.Matrix
import android.graphics.Paint
import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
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
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaTheme
import elea.core.CropBox
import elea.core.CropGrip
import elea.core.PhotoDraft
import elea.core.PhotoEdit
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/** Around the crop, so that its handles stay clear of the edges, where Android takes a finger for a way back. */
private val Margin = 28.dp

/** From how far a finger takes hold of a side or corner. */
private val Reach = 28.dp

/** What a screen reader finds a side of the crop by. */
private val Target = 48.dp

/** How much of the crop one action of a screen reader moves it by, and enlarges it by. */
private const val MOVE = 0.1
private const val GROWTH = 1.15

private val smooth = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)

/** The [photo] without its edit, turned as [state] says, with the crop over it for fingers to change. */
@Composable
internal fun CropStage(
    state: EditorState,
    photo: Bitmap,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    var touched by remember { mutableStateOf(false) }
    val margin = with(LocalDensity.current) { Margin.toPx() }
    Box(
        modifier
            .clipToBounds()
            .onSizeChanged {
                state.room = Rect(Offset.Zero, Size(it.width.toFloat(), it.height.toFloat())).deflate(margin)
            }.systemGestureExclusion()
            .pointerInput(state) {
                detectCropping(state, scope, onTouch = { touched = it }) {
                    haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                }
            },
    ) {
        Canvas(Modifier.fillMaxSize().describedCrop(state, labels)) {
            if (state.room.isEmpty) return@Canvas
            if (state.compares) drawOriginal(state, photo) else drawEdit(state, photo)
        }
        Overlay(state, touched)
        SIDES.forEach { (grip, label) -> SideForReaders(state, grip, label, labels) }
    }
}

private val SIDES =
    listOf(
        CropGrip(-1, 0) to R.string.edit_side_left,
        CropGrip(0, -1) to R.string.edit_side_top,
        CropGrip(1, 0) to R.string.edit_side_right,
        CropGrip(0, 1) to R.string.edit_side_bottom,
    )

/** Dims what the crop leaves out, less so while it is [touched], and draws its handles. */
@Composable
private fun Overlay(
    state: EditorState,
    touched: Boolean,
) {
    val scrim = MaterialTheme.colorScheme.background
    val colours = EleaTheme.colors
    Canvas(Modifier.fillMaxSize()) {
        if (state.compares || state.room.isEmpty) return@Canvas
        val crop = state.placement.rectOf(state.draft.crop)
        clipRect(crop.left, crop.top, crop.right, crop.bottom, ClipOp.Difference) {
            drawRect(scrim, alpha = if (touched) 0.6f else 0.85f)
        }
        if (touched) drawThirds(crop, colours.mark, colours.markEdge)
        drawHandles(crop, colours.mark, colours.markEdge)
    }
}

/** The photo as it is without the edit, all of it. */
private fun DrawScope.drawOriginal(
    state: EditorState,
    photo: Bitmap,
) {
    val whole = PhotoDraft(state.draft.size)
    drawPhoto(photo, PhotoEdit.NONE, whole, Placement.of(whole.crop, state.room), Swing())
}

private fun DrawScope.drawEdit(
    state: EditorState,
    photo: Bitmap,
) = drawPhoto(photo, state.draft.edit, state.draft, state.placement, state.swing)

private fun DrawScope.drawPhoto(
    photo: Bitmap,
    edit: PhotoEdit,
    draft: PhotoDraft,
    placement: Placement,
    swing: Swing,
) {
    val matrix = Matrix()
    matrix.setScale(draft.size.width / photo.width.toFloat(), draft.size.height / photo.height.toFloat())
    matrix.postConcat(edit.matrix(draft.size).toMatrix())
    matrix.postScale(placement.scale, placement.scale)
    matrix.postTranslate(placement.origin.x, placement.origin.y)
    val middle = placement.rectOf(draft.crop).center
    matrix.postRotate(swing.degrees, middle.x, middle.y)
    matrix.postScale(swing.scale * swing.scaleX, swing.scale, middle.x, middle.y)
    drawContext.canvas.nativeCanvas.drawBitmap(photo, matrix, smooth)
}

private fun DrawScope.drawThirds(
    crop: Rect,
    colour: Color,
    edge: Color,
) {
    for ((paint, width) in listOf(edge to 2.dp, colour to 1.dp)) {
        for (part in 1..2) {
            val x = crop.left + crop.width * part / 3
            val y = crop.top + crop.height * part / 3
            drawLine(paint, Offset(x, crop.top), Offset(x, crop.bottom), width.toPx(), alpha = 0.6f)
            drawLine(paint, Offset(crop.left, y), Offset(crop.right, y), width.toPx(), alpha = 0.6f)
        }
    }
}

/** A line around the crop, and thick ones for its corners and sides. */
private fun DrawScope.drawHandles(
    crop: Rect,
    colour: Color,
    edge: Color,
) {
    drawRect(edge, crop.topLeft, crop.size, style = Stroke(3.dp.toPx()))
    drawRect(colour, crop.topLeft, crop.size, style = Stroke(1.5.dp.toPx()))
    val arm = minOf(22.dp.toPx(), crop.width / 3, crop.height / 3)
    val lines = ArrayList<Pair<Offset, Offset>>()
    for (corner in listOf(crop.topLeft, crop.topRight, crop.bottomLeft, crop.bottomRight)) {
        lines += corner to corner.copy(x = corner.x + if (corner.x == crop.left) arm else -arm)
        lines += corner to corner.copy(y = corner.y + if (corner.y == crop.top) arm else -arm)
    }
    val (alongX, alongY) = Offset(arm / 2, 0f) to Offset(0f, arm / 2)
    lines += listOf(crop.topCenter, crop.bottomCenter).map { it - alongX to it + alongX }
    lines += listOf(crop.centerLeft, crop.centerRight).map { it - alongY to it + alongY }
    for ((paint, width) in listOf(edge to 7.dp, colour to 5.dp)) {
        lines.forEach { (from, to) -> drawLine(paint, from, to, width.toPx(), StrokeCap.Round) }
    }
}

/**
 * What fingers do to the crop: one at a side or corner drags that, one elsewhere the photo below it, and two enlarge the
 * photo as well. [onRatio] is called as a crop without a ratio of its own comes to one of the usual ones.
 */
private suspend fun PointerInputScope.detectCropping(
    state: EditorState,
    scope: CoroutineScope,
    onTouch: (Boolean) -> Unit,
    onRatio: () -> Unit,
) = awaitEachGesture {
    val down = awaitFirstDown()
    down.consume()
    val start = state.draft
    val grip = gripAt(down.position, state.placement.rectOf(start.crop), Reach.toPx())
    var moves = false
    var pinches = false
    state.begin()
    onTouch(true)
    try {
        do {
            val event = awaitPointerEvent()
            val scale = state.placement.scale.toDouble()
            if (event.changes.count { it.pressed && it.previousPressed } >= 2) {
                // The first of two fingers meant nothing by itself.
                if (moves && !pinches && grip != null) {
                    state.show(start)
                    scope.launch { state.settle() }
                }
                pinches = true
                val centre = event.calculateCentroid(useCurrent = false)
                if (centre.isSpecified) state.pinch(centre, event.calculatePan(), event.calculateZoom())
            } else if (!pinches) {
                val at = event.changes.firstOrNull { it.id == down.id }?.position ?: down.position
                val distance = at - down.position
                if (!moves && distance.getDistance() > viewConfiguration.touchSlop) {
                    moves = true
                    if (grip != null) state.hold()
                }
                if (moves && grip != null) {
                    val before = state.draft.nearRatio()
                    state.show(start.dragged(grip, distance.x / scale, distance.y / scale))
                    val ratio = state.draft.nearRatio()
                    if (ratio != null && ratio != before) onRatio()
                } else if (moves) {
                    state.pinch(at, event.calculatePan(), factor = 1f)
                }
            }
            event.changes.forEach { it.consume() }
        } while (event.changes.any { it.pressed })
    } finally {
        state.end()
        onTouch(false)
        if (grip != null) scope.launch { state.settle() }
    }
}

/** Moves the photo below the crop with the fingers around [centre], and enlarges it there. */
private fun EditorState.pinch(
    centre: Offset,
    distance: Offset,
    factor: Float,
) {
    val at = (centre - placement.origin) / placement.scale
    val enlarged = if (factor == 1f) draft else draft.zoomed(factor.toDouble(), at.x.toDouble(), at.y.toDouble())
    val scale = Placement.of(enlarged.crop, room).scale.toDouble()
    show(enlarged.moved(-distance.x / scale, -distance.y / scale))
}

/** The crop as a screen reader tells it, with a way to move it and to change its size. */
@Composable
private fun Modifier.describedCrop(
    state: EditorState,
    labels: Labels,
): Modifier {
    val label = stringResource(R.string.edit_crop)
    val percent = { part: Double -> labels.number((part * 100).roundToInt()) }
    val place =
        state.draft.edit.crop.run {
            stringResource(R.string.face_editor_place, percent(left), percent(top), percent(width), percent(height))
        }
    val moves =
        listOf(
            R.string.move_left to Offset(-1f, 0f),
            R.string.move_right to Offset(1f, 0f),
            R.string.move_up to Offset(0f, -1f),
            R.string.move_down to Offset(0f, 1f),
        ).map { (text, way) -> stringResource(text) to { draft: PhotoDraft -> draft.stepped(way) } }
    val sizes =
        listOf(R.string.make_larger to 1 / GROWTH, R.string.make_smaller to GROWTH)
            .map { (text, factor) -> stringResource(text) to { draft: PhotoDraft -> draft.enlarged(factor) } }
    return semantics {
        contentDescription = label
        stateDescription = place
        customActions =
            (moves + sizes).map { (text, step) ->
                CustomAccessibilityAction(text) {
                    state.change(step(state.draft))
                    true
                }
            }
    }
}

private fun PhotoDraft.stepped(way: Offset) = moved(way.x * crop.width * MOVE, way.y * crop.height * MOVE)

private fun PhotoDraft.enlarged(factor: Double) = zoomed(factor, crop.centreX, crop.centreY)

/** A side of the crop for a screen reader, which moves it as it does a slider. */
@Composable
private fun SideForReaders(
    state: EditorState,
    grip: CropGrip,
    @StringRes label: Int,
    labels: Labels,
) {
    val name = stringResource(label)
    val draft = state.draft
    val length = if (grip.across != 0) draft.frame.width else draft.frame.height
    val at = (draft.crop.sideAt(grip) / length).toFloat()
    val told = stringResource(R.string.edit_percent, labels.number((at * 100).roundToInt()))
    Box(
        Modifier
            .offset {
                val crop = state.placement.rectOf(state.draft.crop)
                val middle =
                    Offset(
                        crop.center.x + grip.across * crop.width / 2,
                        crop.center.y + grip.down * crop.height / 2,
                    )
                val half = Target.toPx() / 2
                IntOffset((middle.x - half).roundToInt(), (middle.y - half).roundToInt())
            }.size(Target)
            .semantics {
                contentDescription = name
                stateDescription = told
                progressBarRangeInfo = ProgressBarRangeInfo(at.coerceIn(0f, 1f), 0f..1f)
                setProgress { target ->
                    val now = state.draft
                    val distance = target * length - now.crop.sideAt(grip)
                    state.change(now.dragged(grip, distance, distance))
                    true
                }
            },
    )
}

private fun CropBox.sideAt(grip: CropGrip): Double =
    if (grip.across != 0) centreX + grip.across * width / 2 else centreY + grip.down * height / 2
