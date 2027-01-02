package elea.android.ui.photos.edit

import android.graphics.Bitmap
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RangeSlider
import androidx.compose.material3.RangeSliderState
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.IconSwitch
import elea.android.ui.components.moveTo
import elea.android.ui.components.rememberSliderPlace
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaTheme
import elea.core.BrightnessRange
import elea.core.MOST_MASKS
import elea.core.Mask
import elea.core.MaskKind
import elea.core.TintRange
import elea.engine.Brush
import elea.engine.MaskName
import elea.engine.get
import elea.engine.swatch
import elea.engine.with
import kotlin.math.roundToInt

/** What brightness and percentages are between. */
private val PERCENT = 0.0..100.0

/** How softly a circle fades and a brush paints at first. */
private const val SOFT = 50.0

private val MaskPart.label: Int
    @StringRes
    get() =
        when (this) {
            MaskPart.BRIGHTNESS -> R.string.edit_mask_brightness
            MaskPart.TOLERANCE -> R.string.edit_mask_tolerance
            MaskPart.FEATHER -> R.string.edit_mask_feather
            else -> checkNotNull(setting).label
        }

/** What the chosen mask has of this; empty for what changes nothing. */
@Composable
private fun MaskPart.toldOf(
    tool: MaskTool,
    labels: Labels,
): String {
    val mask = tool.mask ?: return ""
    val setting = setting
    return when {
        this == MaskPart.BRIGHTNESS -> {
            mask.brightness?.told(labels).orEmpty()
        }

        this == MaskPart.TOLERANCE -> {
            mask.color?.let { labels.number(it.tolerance.roundToInt()) }.orEmpty()
        }

        setting == null -> {
            tool.alone
                ?.circle
                ?.feather
                ?.takeIf { it != SOFT }
                ?.let { labels.number(it.roundToInt()) }
                .orEmpty()
        }

        mask[setting] == 0.0 -> {
            ""
        }

        else -> {
            labels.amount(setting, mask[setting])
        }
    }
}

@Composable
private fun BrightnessRange.told(labels: Labels) =
    stringResource(
        if (inverted) R.string.edit_mask_range_but else R.string.edit_mask_range,
        labels.number(low.roundToInt()),
        labels.number(high.roundToInt()),
    )

/** What a swipe over the photo changes of the chosen mask; null for nothing, and while a finger paints. */
@Composable
internal fun dialOf(
    tool: MaskTool,
    labels: Labels,
): Dial? = if (tool.paints) null else tool.mask?.let { dialOf(tool, it, tool.part, labels) }

/** Null for what is no single number. */
@Composable
private fun dialOf(
    tool: MaskTool,
    mask: Mask,
    part: MaskPart,
    labels: Labels,
): Dial? {
    val (setting, alone, colour) = Triple(part.setting, tool.alone, mask.color)
    val circle = alone?.circle
    val name = stringResource(part.label)
    return when {
        setting != null -> {
            val value = mask[setting]
            val amount = Amount(value, labels.amount(setting, value), setting.range, setting.step, mark = setting.mark)
            Dial(name, amount) { tool.with(mask.with(setting, it)) }
        }

        part == MaskPart.TOLERANCE && colour != null -> {
            val told = labels.number(colour.tolerance.roundToInt())
            val amount = Amount(colour.tolerance, told, PERCENT, 1.0, TintRange.USUAL)
            Dial(name, amount) { tool.with(mask.copy(color = colour.copy(tolerance = it))) }
        }

        part == MaskPart.FEATHER && circle != null -> {
            val amount = Amount(circle.feather, labels.number(circle.feather.roundToInt()), PERCENT, 1.0, SOFT)
            Dial(name, amount) { tool.withShape(alone.copy(circle = circle.copy(feather = it))) }
        }

        else -> {
            null
        }
    }
}

/**
 * The masks of a photo, and what the chosen one of them changes. By [tint] the user picks what colour it is left in, which
 * is null where the server does not draw that, nor further shapes and all but a range unless it [does][joins]. The
 * [subjects] are null as well where there is nothing to say of them. While one of the persons in the [photo] is to be
 * chosen, that [choice] takes the place of the rest.
 */
@Composable
internal fun MaskControls(
    state: EditorState,
    tool: MaskTool,
    tint: PhotoPicker<TintRange>?,
    joins: Boolean,
    subjects: SubjectOffer?,
    choice: PersonChoice?,
    photo: Bitmap,
    labels: Labels,
    space: ToolSpace,
    modifier: Modifier = Modifier,
) {
    val mask = tool.mask
    val ranges = Ranges(tint, joins)
    if (space == ToolSpace.BESIDE || space == ToolSpace.NARROW) {
        Column(modifier.verticalScroll(rememberScrollState()).padding(vertical = 8.dp)) {
            if (choice != null) {
                PersonCuts(choice, photo, state.draft)
            } else if (space == ToolSpace.NARROW) {
                MaskChoice(tool, labels)
                Row(Modifier.align(Alignment.End).padding(horizontal = 4.dp)) {
                    MaskActions(tool, joins, subjects, labels)
                }
            } else {
                MaskRow(tool, joins, subjects, labels) { MaskChoice(tool, labels, it) }
            }
            if (subjects != null) SubjectState(subjects.search, tool, labels)
            when {
                choice != null -> {}

                tool.paints -> {
                    BrushControls(tool, labels, isInLine = space == ToolSpace.BESIDE && fitsInLine())
                }

                mask == null -> {
                    About()
                }

                space == ToolSpace.NARROW -> {
                    PartList(state, tool, ranges, mask, labels)
                }

                else -> {
                    PartSliders(state, tool, ranges, mask, labels)
                }
            }
        }
        return
    }
    val isInLine = space == ToolSpace.LOW && fitsInLine()
    val apart = Modifier.padding(horizontal = 24.dp)
    Column(modifier, Arrangement.spacedBy(if (space == ToolSpace.LOW) 0.dp else 8.dp)) {
        // What is chosen among stays in sight, however large the text makes the controls.
        Box(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            when {
                choice != null -> PersonCuts(choice, photo, state.draft)
                tool.paints -> BrushControls(tool, labels, fitsInLine())
                mask == null -> About()
                else -> PartSlider(state, tool, ranges, mask, tool.part, labels, apart, isInLine)
            }
        }
        if (mask != null && !tool.paints && choice == null) PartChips(tool, labels)
        if (subjects != null) SubjectState(subjects.search, tool, labels)
        if (choice != null) return@Column
        if (space == ToolSpace.LOW) {
            MaskRow(tool, joins, subjects, labels) { MaskChoice(tool, labels, it) }
        } else {
            if (tool.shapeNames.size > 1) ShapeChips(tool, labels)
            MaskRow(tool, joins, subjects, labels) { MaskChips(tool, labels, it) }
        }
    }
}

@Composable
private fun About() =
    Text(
        stringResource(R.string.edit_masks_about),
        Modifier.padding(horizontal = 24.dp, vertical = 8.dp),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyMedium,
    )

/** Which part of the chosen mask the slider changes. */
@Composable
private fun PartChips(
    tool: MaskTool,
    labels: Labels,
) = Row(
    Modifier
        .fillMaxWidth()
        .horizontalScroll(rememberScrollState())
        .padding(horizontal = 16.dp)
        .selectableGroup(),
    Arrangement.spacedBy(8.dp),
) {
    tool.parts.forEach { part ->
        val isChosen = part == tool.part
        // That of the chosen one stands above the slider, and here would move the others while it changes.
        val told = if (isChosen) "" else part.toldOf(tool, labels)
        FilterChip(
            selected = isChosen,
            onClick = { tool.choose(part) },
            label = { Text("${stringResource(part.label)} $told".trim(), maxLines = 1) },
        )
    }
}

/** A slider for each part of the [mask]. Touched, it is chosen. */
@Composable
private fun PartSliders(
    state: EditorState,
    tool: MaskTool,
    ranges: Ranges,
    mask: Mask,
    labels: Labels,
) = Column(Modifier.padding(horizontal = 16.dp)) {
    val isInLine = fitsInLine()
    tool.parts.forEach { part ->
        val touched =
            Modifier.pointerInput(tool, part) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial)
                    tool.choose(part)
                }
            }
        PartSlider(state, tool, ranges, mask, part, labels, touched, isInLine, isChosen = part == tool.part)
    }
}

/** The parts of the [mask] with their values, below each other in little width, and the slider of the chosen one. */
@Composable
private fun PartList(
    state: EditorState,
    tool: MaskTool,
    ranges: Ranges,
    mask: Mask,
    labels: Labels,
) = Column(Modifier.padding(4.dp).selectableGroup()) {
    tool.parts.forEach { part ->
        if (part == tool.part) {
            val shown =
                Modifier
                    .clip(MaterialTheme.shapes.medium)
                    .background(MaterialTheme.colorScheme.secondaryContainer)
                    .padding(horizontal = 12.dp)
            PartSlider(state, tool, ranges, mask, part, labels, shown)
        } else {
            Item(
                stringResource(part.label),
                part.toldOf(tool, labels),
                Modifier.selectable(false, role = Role.RadioButton) { tool.choose(part) },
            )
        }
    }
}

@Composable
private fun PartSlider(
    state: EditorState,
    tool: MaskTool,
    ranges: Ranges,
    mask: Mask,
    part: MaskPart,
    labels: Labels,
    modifier: Modifier = Modifier,
    isInLine: Boolean = false,
    isChosen: Boolean = false,
) {
    val dial = dialOf(tool, mask, part, labels)
    if (dial == null) {
        // Beside two icons a line leaves its two ends too little of the way.
        BrightnessSlider(state, tool, mask, labels, modifier, isInLine && !ranges.canInvert, isChosen) {
            RangeSwitches(mask.brightness, ranges, tool::leaveRange)
        }
        return
    }
    val range = mask.color?.takeIf { part == MaskPart.TOLERANCE }
    if (range == null) {
        AmountSlider(state, dial, modifier, isInLine, track = part.setting?.track(), isChosen = isChosen)
    } else {
        Column(modifier) {
            AmountSlider(state, dial, isInLine = isInLine, isChosen = isChosen) { TintMark(range, tool::untint) }
            if (ranges.canInvert) TintSides(range, tool::leaveColour)
        }
    }
}

/** Whether a mask is left in the colour of a [range] or in all others. */
@Composable
private fun TintSides(
    range: TintRange,
    onChoose: (Boolean) -> Unit,
) = Row(
    Modifier.horizontalScroll(rememberScrollState()).selectableGroup(),
    Arrangement.spacedBy(8.dp),
) {
    listOf(R.string.edit_mask_tint_only to false, R.string.edit_mask_tint_but to true).forEach { (text, but) ->
        FilterChip(range.inverted == but, { onChoose(but) }, { Text(stringResource(text), maxLines = 1) })
    }
}

/** Whether a mask is left everywhere but in its brightness [range], and whether a tap on the photo picks a colour for it. */
@Composable
private fun RangeSwitches(
    range: BrightnessRange?,
    ranges: Ranges,
    onInvert: (Boolean) -> Unit,
) = Row {
    if (ranges.canInvert) {
        val name = stringResource(R.string.edit_mask_range_invert)
        val isOn = range?.inverted == true
        IconSwitch(R.drawable.lucide_contrast, name, isOn, enabled = range != null, onChange = onInvert)
    }
    if (ranges.tint != null) {
        val name = stringResource(R.string.edit_mask_tint_pick)
        IconSwitch(R.drawable.lucide_pipette, name, ranges.tint.isOn, onChange = ranges.tint::turn)
    }
}

/** What a mask can be narrowed by besides its shapes: a colour that [tint] picks, and all but what a range leaves. */
@Immutable
private class Ranges(
    val tint: PhotoPicker<TintRange>?,
    val canInvert: Boolean,
)

/** What the colour of a [range] looks like, and what does without it. */
@Composable
private fun TintMark(
    range: TintRange,
    onRemove: () -> Unit,
) = Row(Modifier.padding(start = 8.dp), verticalAlignment = Alignment.CenterVertically) {
    val outline = MaterialTheme.colorScheme.outline
    Box(Modifier.size(18.dp).background(Color(range.swatch), CircleShape).border(1.dp, outline, CircleShape))
    IconAction(R.drawable.lucide_x, stringResource(R.string.edit_mask_tint_remove), onClick = onRemove)
}

/** A slider with two ends for how bright the photo has to be where the [mask] is. All of it is no range. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BrightnessSlider(
    state: EditorState,
    tool: MaskTool,
    mask: Mask,
    labels: Labels,
    modifier: Modifier,
    isInLine: Boolean,
    isChosen: Boolean,
    beside: @Composable () -> Unit,
) {
    val name = stringResource(R.string.edit_mask_brightness)
    val back = stringResource(R.string.edit_neutral, name)
    val range = mask.brightness ?: BrightnessRange.ALL
    val told = range.told(labels)
    val haptics = LocalHapticFeedback.current
    val marks = remember { Marks(PERCENT, 5.0) }
    val ends = EleaTheme.colors.run { listOf(dark, light) }
    SliderLayout(
        title = { SliderTitle(name, isChosen) },
        number = {
            SliderNumber(told, back, enabled = mask.brightness != null) {
                state.change(tool.with(mask.copy(brightness = null)))
            }
        },
        slider = {
            val places = remember { RangeSliderState(range.low.toFloat(), range.high.toFloat(), trackRange = 0f..100f) }
            places.moveTo(range.low.toFloat(), range.high.toFloat())
            RangeSlider(
                places,
                onValueChange = { ends ->
                    val (low, high) = ends.start.roundToInt().toDouble() to ends.endInclusive.roundToInt().toDouble()
                    val next = range.copy(low = low, high = maxOf(low, high))
                    if (next == range) return@RangeSlider
                    (marks.tick(range.low, next.low) ?: marks.tick(range.high, next.high))
                        ?.let(haptics::performHapticFeedback)
                    state.begin()
                    state.show(tool.with(mask.copy(brightness = next.takeIf { it != BrightnessRange.ALL })))
                },
                Modifier.systemGestureExclusion().semantics {
                    contentDescription = name
                    stateDescription = told
                },
                onValueChangeFinished = state::end,
                track = { Track(ends) },
            )
        },
        isInLine,
        modifier,
        beside,
    )
}

/** How the brush paints. */
@Composable
private fun BrushControls(
    tool: MaskTool,
    labels: Labels,
    isInLine: Boolean,
) = Column(Modifier.padding(horizontal = 24.dp)) {
    val brush = tool.brush
    // As high before the first stroke as after it, so that the photo stays where it is.
    Box(Modifier.heightIn(min = 48.dp), Alignment.CenterStart) {
        if (tool.alone == null) {
            Text(
                stringResource(if (tool.mask == null) R.string.edit_brush_about else R.string.edit_shape_brush_about),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        } else {
            Row(Modifier.selectableGroup(), Arrangement.spacedBy(8.dp)) {
                IconChip(stringResource(R.string.edit_brush_paint), R.drawable.lucide_brush, !brush.erases) {
                    tool.change(brush.copy(erases = false))
                }
                IconChip(stringResource(R.string.edit_brush_erase), R.drawable.lucide_eraser, brush.erases) {
                    tool.change(brush.copy(erases = true))
                }
            }
        }
    }
    val size = Amount(brush.size, labels.number(brush.size.roundToInt()), Brush.SIZES, 1.0, Brush.MIDDLE)
    BrushSlider(tool, stringResource(R.string.edit_brush_size), size, isInLine) { brush.copy(size = it) }
    val softness = Amount(brush.softness, labels.number(brush.softness.roundToInt()), PERCENT, 1.0, SOFT)
    BrushSlider(tool, stringResource(R.string.edit_mask_feather), softness, isInLine) { brush.copy(softness = it) }
    if (tool.room == 0) {
        Text(
            stringResource(R.string.edit_brush_full),
            Modifier.padding(vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

/** Changes an [amount] of the brush, which is no step of the edit. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun BrushSlider(
    tool: MaskTool,
    name: String,
    amount: Amount,
    isInLine: Boolean,
    change: (Double) -> Brush,
) {
    val back = stringResource(R.string.edit_neutral, name)
    val haptics = LocalHapticFeedback.current
    SliderLayout(
        title = { SliderTitle(name, isChosen = false) },
        number = {
            SliderNumber(amount.told, back, enabled = amount.value != amount.neutral) {
                tool.change(change(amount.neutral))
            }
        },
        slider = {
            Slider(
                rememberSliderPlace(
                    amount.value.toFloat(),
                    amount.range.run { start.toFloat()..endInclusive.toFloat() },
                ),
                onValueChange = { place ->
                    val next = amount.stepAt(place)
                    amount.marks.tick(amount.value, next)?.let(haptics::performHapticFeedback)
                    tool.isSizing = true
                    tool.change(change(next))
                },
                Modifier.systemGestureExclusion().semantics {
                    contentDescription = name
                    stateDescription = amount.told
                },
                onValueChangeFinished = { tool.isSizing = false },
                track = { Track(colours = null, it, enabled = true) },
            )
        },
        isInLine,
        Modifier,
    )
}
