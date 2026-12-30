package elea.android.ui.photos.edit

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaTheme
import elea.core.Place

/** How far a ring stays off the pupil, and how small it is at least, so that what became of that can be seen. */
private val Gap = 3.dp
private val LeastRing = 8.dp

/** How well the rings are to be seen that are not chosen. */
private const val OTHERS = 0.6f

/** Shows over the photo of a [PhotoStage] a ring around each corrected eye, and where one is being looked for. */
@Composable
internal fun EyeStage(
    state: EditorState,
    tool: EyeTool,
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
            drawEyes(state, tool, placement, pen, pulse.value)
            val moved = tool.moved ?: return@Canvas
            tool.finger?.let { finger ->
                drawLoupe(state, darkroom, finger, placement, pen) { map, _ ->
                    drawEyeRing(moved.second, moved.first.radius, map, pen)
                }
            }
        }
        if (tool.hasMarks && !state.compares) EyesForReaders(state, tool, zoom, labels)
    }
}

private fun DrawScope.drawEyes(
    state: EditorState,
    tool: EyeTool,
    placement: Placement,
    pen: Pen,
    pulse: Float,
) {
    val map = StageMap(state.draft, placement)
    val crop = placement.rectOf(state.draft.crop)
    clipRect(crop.left, crop.top, crop.right, crop.bottom) {
        tool.awaited.forEach { drawEyeRing(it, 0.0, map, pen.faded(pulse)) }
        if (!tool.hasMarks) return@clipRect
        state.eyes.forEachIndexed { index, eye ->
            if (tool.isLeaving(eye)) return@forEachIndexed
            val place = tool.moved?.takeIf { it.first == eye }?.second ?: eye.at
            drawEyeRing(place, eye.radius, map, if (index == tool.index) pen else pen.faded(OTHERS))
        }
    }
}

private fun DrawScope.drawEyeRing(
    place: Place,
    radius: Double,
    map: StageMap,
    pen: Pen,
) {
    val middle = map.pointOf(place)
    val reach = (radius * map.longAt(middle)).toFloat() + Gap.toPx()
    drawRing(middle, maxOf(reach, LeastRing.toPx()), pen)
}

/** The corrected eyes for a screen reader, which chooses them and by an action leaves them as they were. */
@Composable
private fun EyesForReaders(
    state: EditorState,
    tool: EyeTool,
    zoom: StageZoom,
    labels: Labels,
) {
    val delete = stringResource(R.string.edit_eye_delete)
    // One for all, as there may be a hundred.
    val map = remember(state, zoom) { derivedStateOf { StageMap(state.draft, zoom.placementOf(state)) } }
    val atRest = StageMap(state.draft, Placement(1f, Offset.Zero))
    state.eyes.forEachIndexed { index, eye ->
        if (atRest.pointOf(eye.at) !in atRest || tool.isLeaving(eye)) return@forEachIndexed
        val name = stringResource(R.string.edit_eye_name, labels.number(index + 1))
        Box(
            Modifier.at(map, eye.at).semantics {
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
}
