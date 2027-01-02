package elea.android.ui.photos.edit

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.FilterChip
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.IconSwitch
import elea.android.ui.photos.Labels
import elea.core.MAX_TILT
import elea.core.Tilt
import elea.engine.CropRatio
import kotlinx.coroutines.launch
import kotlin.math.roundToInt

/**
 * Straightens, turns and crops the photo of [state], and [tilts] it on servers that draw that. [onLevel] does the first
 * and the last by the lines in the photo.
 */
@Composable
internal fun CropControls(
    state: EditorState,
    labels: Labels,
    tilts: Boolean,
    showsTilts: Boolean,
    onShowTilts: (Boolean) -> Unit,
    onLevel: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Column(modifier, horizontalAlignment = Alignment.CenterHorizontally) {
        Ruler(
            state.draft.straighten,
            stringResource(R.string.edit_degrees, labels.degrees(state.draft.straighten)),
            onBegin = state::begin,
            onChange = {
                state.show(state.draft.straightenedTo(it))
                state.draft.straighten
            },
            onEnd = state::end,
        ) {
            if (tilts) {
                val name = stringResource(R.string.edit_perspective)
                IconSwitch(R.drawable.lucide_rotate_3d, name, showsTilts, onChange = onShowTilts)
            }
        }
        AnimatedVisibility(tilts && showsTilts) {
            Column(Modifier.padding(horizontal = 24.dp)) {
                Tilt.entries.forEach { TiltSlider(state, it, labels) }
            }
        }
        Ratios(state)
        FlowRow(
            Modifier.padding(horizontal = 12.dp),
            Arrangement.spacedBy(12.dp, Alignment.CenterHorizontally),
            Arrangement.spacedBy(4.dp),
            Alignment.CenterVertically,
        ) {
            Turns(state, onLevel)
            if (state.draft.ratio.hasOrientation) Orientations(state)
        }
    }
}

/** Tilts the photo as it is seen, however it is turned. */
@Composable
private fun TiltSlider(
    state: EditorState,
    way: Tilt,
    labels: Labels,
) {
    val value = state.draft.tilt[way]
    AmountSlider(
        state,
        Dial(
            stringResource(way.label),
            Amount(value, labels.signed(value.roundToInt()), -MAX_TILT..MAX_TILT, step = 1.0),
        ) { state.now.copy(draft = state.draft.tiltedTo(way, it)) },
        isInLine = fitsInLine(),
    )
}

internal val Tilt.label: Int
    @StringRes
    get() = if (this == Tilt.VERTICAL) R.string.edit_perspective_vertical else R.string.edit_perspective_horizontal

@Composable
private fun Turns(
    state: EditorState,
    onLevel: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    Row {
        IconAction(R.drawable.lucide_rotate_ccw_square, stringResource(R.string.action_turn_left)) {
            scope.launch { state.turn(-1) }
        }
        IconAction(R.drawable.lucide_rotate_cw_square, stringResource(R.string.action_turn_right)) {
            scope.launch { state.turn(1) }
        }
        IconAction(R.drawable.lucide_carets_to_axis_dashed_vertical, stringResource(R.string.edit_mirror)) {
            scope.launch { state.mirror() }
        }
        IconAction(R.drawable.lucide_wand_sparkles, stringResource(R.string.edit_automatic), onClick = onLevel)
    }
}

/** The ratios a crop can be kept to; off are those the photo is too small for. */
@Composable
private fun Ratios(state: EditorState) {
    val draft = state.draft
    val label = stringResource(R.string.edit_ratio)
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 16.dp)
            .selectableGroup()
            .semantics { contentDescription = label },
        Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
    ) {
        CropRatio.entries.forEach { ratio ->
            val kept = remember(draft, ratio) { draft.with(ratio) }
            FilterChip(
                selected = draft.ratio == ratio,
                onClick = { kept?.let(state::change) },
                label = { Text(stringResource(ratio.label)) },
                enabled = kept != null,
            )
        }
    }
}

private val CropRatio.label: Int
    @StringRes
    get() =
        when (this) {
            CropRatio.FREE -> R.string.edit_ratio_free
            CropRatio.ORIGINAL -> R.string.edit_ratio_original
            CropRatio.SQUARE -> R.string.edit_ratio_square
            CropRatio.FOUR_TO_THREE -> R.string.edit_ratio_4_3
            CropRatio.THREE_TO_TWO -> R.string.edit_ratio_3_2
            CropRatio.SIXTEEN_TO_NINE -> R.string.edit_ratio_16_9
        }

private enum class Orientation(
    val isUpright: Boolean,
    @StringRes val label: Int,
    @DrawableRes val icon: Int,
) {
    ACROSS(false, R.string.edit_across, R.drawable.lucide_rectangle_horizontal),
    UPRIGHT(true, R.string.edit_upright, R.drawable.lucide_rectangle_vertical),
}

@Composable
private fun Orientations(state: EditorState) {
    val draft = state.draft
    val label = stringResource(R.string.edit_orientation)
    SingleChoiceSegmentedButtonRow(Modifier.semantics { contentDescription = label }) {
        Orientation.entries.forEach { orientation ->
            val kept = remember(draft, orientation) { draft.with(orientation.isUpright) }
            SegmentedButton(
                selected = draft.upright == orientation.isUpright,
                onClick = { kept?.let(state::change) },
                shape = SegmentedButtonDefaults.itemShape(orientation.ordinal, Orientation.entries.size),
                enabled = kept != null,
                icon = { EleaIcon(orientation.icon, null, size = 18.dp) },
                label = { Text(stringResource(orientation.label), maxLines = 1) },
            )
        }
    }
}
