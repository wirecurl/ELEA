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

/** How the chosen spot covers what is under it, and the next ones. */
@Composable
internal fun SpotControls(
    tool: SpotTool,
    labels: Labels,
    space: ToolSpace,
    modifier: Modifier = Modifier,
) {
    val isLow = space == ToolSpace.LOW
    val isInLine = (isLow || space == ToolSpace.BESIDE) && fitsInLine()
    Column(modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(if (isLow) 0.dp else 8.dp)) {
        Text(
            stringResource(tool.notice.text),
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
            Ways(tool)
            Row(Modifier.align(Alignment.End).padding(horizontal = 4.dp).heightIn(min = 48.dp)) { SpotActions(tool) }
        } else {
            // As high without a spot as with one.
            Row(Modifier.fillMaxWidth().heightIn(min = 48.dp), verticalAlignment = Alignment.CenterVertically) {
                Ways(tool, Modifier.weight(1f))
                SpotActions(tool)
            }
        }
        SizeSlider(tool, labels, isInLine, Modifier.padding(horizontal = 24.dp))
    }
}

@Composable
private fun Ways(
    tool: SpotTool,
    modifier: Modifier = Modifier,
) = Row(
    modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp).selectableGroup(),
    Arrangement.spacedBy(8.dp),
) {
    IconChip(stringResource(R.string.edit_spot_heal), R.drawable.lucide_bandage, !tool.copies) { tool.copy(false) }
    IconChip(stringResource(R.string.edit_spot_copy), R.drawable.lucide_stamp, tool.copies) { tool.copy(true) }
}

@Composable
private fun SpotActions(tool: SpotTool) {
    if (tool.spot != null) {
        IconAction(R.drawable.lucide_trash, stringResource(R.string.edit_spot_delete)) { tool.delete() }
    }
    // Last, so that it stays where it is as spots are chosen and deleted.
    if (tool.marks.isNotEmpty()) {
        // There are none over all of the screen.
        val isOn = tool.hasMarks
        IconSwitch(R.drawable.lucide_eye, stringResource(R.string.edit_spot_show), isOn, enabled = !tool.isFull) {
            tool.showMarks(it)
        }
    }
}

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
                value = size.toFloat(),
                onValueChange = { place ->
                    val next = amount.stepAt(place)
                    amount.marks.tick(size, next)?.let(haptics::performHapticFeedback)
                    tool.resize(next)
                },
                Modifier.systemGestureExclusion().semantics {
                    contentDescription = name
                    stateDescription = amount.told
                },
                valueRange = SPOT_SIZES.run { start.toFloat()..endInclusive.toFloat() },
                onValueChangeFinished = tool::settleSize,
                track = { Track(colours = null, it, enabled = true) },
            )
        },
        isInLine,
        modifier,
    )
}
