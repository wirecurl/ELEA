package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.IconAction
import elea.android.ui.components.IconSwitch
import elea.android.ui.components.rememberSliderPlace
import elea.android.ui.photos.Labels
import elea.engine.NEW_SPOT_SIZE
import elea.engine.SPOT_SIZES
import kotlin.math.roundToInt

private val SpotNotice?.text: Int
    @StringRes
    get() =
        when (this) {
            null -> R.string.edit_spot_about
            SpotNotice.POOR -> R.string.edit_spot_poor
            SpotNotice.NONE -> R.string.edit_spot_none
            SpotNotice.FULL -> R.string.edit_spot_full
        }

private val EyeTool.text: Int
    @StringRes
    get() =
        when {
            needsFile -> R.string.edit_eye_file
            notice == EyeNotice.NONE -> R.string.edit_eye_none
            notice == EyeNotice.FULL -> R.string.edit_eye_full
            else -> R.string.edit_eye_about
        }

/** How the chosen spot covers what is under it, and the next ones, or what becomes of red [eyes]. */
@Composable
internal fun SpotControls(
    tool: SpotTool,
    eyes: EyeTool?,
    labels: Labels,
    space: ToolSpace,
    modifier: Modifier = Modifier,
) {
    val isLow = space == ToolSpace.LOW
    val open = eyes?.takeIf { it.isOn }
    val isInLine = (isLow || space == ToolSpace.BESIDE) && fitsInLine()
    Column(modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(if (isLow) 0.dp else 8.dp)) {
        Text(
            stringResource(open?.text ?: tool.notice.text),
            Modifier
                .fillMaxWidth()
                .padding(horizontal = 24.dp)
                .semantics { liveRegion = LiveRegionMode.Polite },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            // As high for nearly every text, so that the photo stays where it is.
            minLines = 2,
            style = MaterialTheme.typography.bodyMedium,
        )
        if (space == ToolSpace.NARROW) {
            Ways(tool, eyes)
            Row(Modifier.align(Alignment.End).padding(horizontal = 4.dp).heightIn(min = 48.dp)) {
                if (open == null) SpotActions(tool) else EyeActions(open)
            }
        } else {
            // As high without a spot as with one.
            Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                Ways(tool, eyes, Modifier.weight(1f))
                if (open == null) SpotActions(tool) else EyeActions(open)
            }
        }
        if (open == null) SizeSlider(tool, labels, isInLine, Modifier.padding(horizontal = 24.dp))
    }
}

@Composable
private fun Ways(
    tool: SpotTool,
    eyes: EyeTool?,
    modifier: Modifier = Modifier,
) = Row(
    modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp).selectableGroup(),
    Arrangement.spacedBy(8.dp),
) {
    val isEyes = eyes?.isOn == true
    val coverBy = { copies: Boolean ->
        eyes?.turn(false)
        tool.copy(copies)
    }
    Way(R.string.edit_spot_heal, !isEyes && !tool.copies) { coverBy(false) }
    Way(R.string.edit_spot_copy, !isEyes && tool.copies) { coverBy(true) }
    if (eyes != null) {
        Way(R.string.edit_eyes, isEyes) {
            tool.leave()
            eyes.turn(true)
        }
    }
}

@Composable
private fun Way(
    @StringRes name: Int,
    isChosen: Boolean,
    onChoose: () -> Unit,
) = FilterChip(isChosen, onChoose, { Text(stringResource(name), maxLines = 1) })

@Composable
private fun SpotActions(tool: SpotTool) {
    if (tool.spot != null) {
        IconAction(R.drawable.lucide_trash, stringResource(R.string.edit_spot_delete)) { tool.delete() }
    }
    if (tool.marks.isNotEmpty()) MarksSwitch(tool.hasMarks, tool.isFull, tool::showMarks)
}

@Composable
private fun EyeActions(tool: EyeTool) {
    if (tool.index != EyeTool.NOBODY) {
        IconAction(R.drawable.lucide_trash, stringResource(R.string.edit_eye_delete)) { tool.delete() }
    }
    if (tool.hasEyes) MarksSwitch(tool.hasMarks, tool.isFull, tool::showMarks)
}

/**
 * Comes last, so that it stays where it is as marks are chosen and deleted. There are none where the photo [isFull].
 */
@Composable
private fun MarksSwitch(
    isOn: Boolean,
    isFull: Boolean,
    onShow: (Boolean) -> Unit,
) = IconSwitch(
    R.drawable.lucide_eye,
    stringResource(R.string.edit_spot_show),
    isOn,
    enabled = !isFull,
    onChange = onShow,
)

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SizeSlider(
    tool: SpotTool,
    labels: Labels,
    isInLine: Boolean,
    modifier: Modifier,
) {
    val name = stringResource(R.string.edit_brush_size)
    val back = stringResource(R.string.edit_neutral, name)
    val haptics = LocalHapticFeedback.current
    val size = tool.size.roundToInt().toDouble()
    val amount = Amount(size, labels.number(size.roundToInt()), SPOT_SIZES, 1.0, NEW_SPOT_SIZE)
    SliderLayout(
        title = { SliderTitle(name, isChosen = false) },
        number = {
            SliderNumber(amount.told, back, enabled = size != NEW_SPOT_SIZE) {
                tool.resize(NEW_SPOT_SIZE)
                tool.settleSize()
            }
        },
        slider = {
            Slider(
                rememberSliderPlace(size.toFloat(), SPOT_SIZES.run { start.toFloat()..endInclusive.toFloat() }),
                onValueChange = { place ->
                    val next = amount.stepAt(place)
                    amount.marks.tick(size, next)?.let(haptics::performHapticFeedback)
                    tool.resize(next)
                },
                Modifier.systemGestureExclusion().semantics {
                    contentDescription = name
                    stateDescription = amount.told
                },
                onValueChangeFinished = tool::settleSize,
                track = { Track(colours = null, it, enabled = true) },
            )
        },
        isInLine,
        modifier,
    )
}
