package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.IconAction
import elea.android.ui.components.IconSwitch
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaColors
import elea.android.ui.theme.EleaTheme
import elea.engine.ColourPart
import elea.engine.ColourRange
import elea.engine.RangePart
import elea.engine.Section
import elea.engine.Setting
import elea.engine.Tone
import elea.engine.TonePart

/** How much colour the tracks of the sliders have. */
private const val VIVID = 0.85f

/**
 * The controls of one [section] of light and colour, on their own or in a list that [scrolls]. The [tool] changes the
 * colour ranges by the photo.
 */
@Composable
internal fun SectionControls(
    state: EditorState,
    section: Section,
    labels: Labels,
    scrolls: Boolean,
    tool: RangeTool?,
    modifier: Modifier = Modifier,
) = when (section) {
    Section.CURVES -> ToneCurve(state, labels, scrolls, modifier)
    Section.RANGES -> tool?.let { Ranges(state, labels, it, modifier) } ?: Unit
    Section.GRADING -> Grading(state, labels, modifier)
}

/** Which of the [choices] the controls below it are about, and beside them [more] and what takes the [section] back. */
@Composable
internal fun <T> SectionChooser(
    state: EditorState,
    section: Section,
    choices: List<Choice<T>>,
    current: T,
    onChoose: (T) -> Unit,
    markOf: (T) -> Color? = { null },
    more: @Composable () -> Unit = {},
) = Row(Modifier.fillMaxWidth().padding(end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
    Row(
        Modifier
            .weight(1f)
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 16.dp)
            .selectableGroup(),
        Arrangement.spacedBy(8.dp),
    ) {
        choices.forEach { choice ->
            val mark = markOf(choice.value)
            val isChosen = choice.value == current
            val place = remember { BringIntoViewRequester() }
            // The photo can choose it, too.
            LaunchedEffect(isChosen) { if (isChosen) place.bringIntoView() }
            FilterChip(
                selected = isChosen,
                onClick = { onChoose(choice.value) },
                label = { Text(choice.label, maxLines = 1) },
                modifier = Modifier.bringIntoViewRequester(place),
                leadingIcon = mark?.let { { Box(Modifier.size(14.dp).background(it, CircleShape)) } },
            )
        }
    }
    more()
    val isChanged = remember(state.colour, section) { state.colour.has(section) }
    val name = stringResource(R.string.edit_section_reset, stringResource(section.label))
    IconAction(R.drawable.lucide_rotate_ccw, name, enabled = isChanged) { state.change(state.colour.without(section)) }
}

@Composable
private fun Ranges(
    state: EditorState,
    labels: Labels,
    tool: RangeTool,
    modifier: Modifier,
) = Column(modifier) {
    val range = tool.range
    val colors = EleaTheme.colors
    val choices = ColourRange.entries.map { Choice(it, stringResource(it.label)) }
    SectionChooser(state, Section.RANGES, choices, range, { tool.range = it }, { colors.wheel(it.degrees, VIVID) }) {
        IconSwitch(R.drawable.lucide_move_vertical, stringResource(R.string.edit_aim), tool.isOn, onChange = tool::turn)
    }
    if (tool.isOn) PartChooser(tool)
    Parts { part, isInLine ->
        Amount(state, RangePart(range, part), labels, Modifier, isInLine, colors.track(range, part))
    }
}

/** What of a range a finger on the photo changes. */
@Composable
private fun PartChooser(tool: RangeTool) =
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 16.dp)
            .selectableGroup(),
        Arrangement.spacedBy(8.dp),
    ) {
        ColourPart.entries.forEach { part ->
            FilterChip(
                selected = part == tool.part,
                onClick = { tool.part = part },
                label = { Text(stringResource(part.label), maxLines = 1) },
            )
        }
    }

@Composable
private fun Grading(
    state: EditorState,
    labels: Labels,
    modifier: Modifier,
) = Column(modifier) {
    var tone by rememberSaveable { mutableStateOf(Tone.SHADOWS) }
    val colors = EleaTheme.colors
    val degrees = state.colour[TonePart(tone, ColourPart.HUE)].toFloat()
    val choices = Tone.entries.map { Choice(it, stringResource(it.label)) }
    SectionChooser(state, Section.GRADING, choices, tone, { tone = it })
    Parts { part, isInLine ->
        Amount(state, TonePart(tone, part), labels, Modifier, isInLine, colors.toneTrack(degrees, part))
    }
    Column(Modifier.padding(horizontal = 16.dp)) {
        for (setting in listOf(Setting.BALANCE, Setting.BLENDING)) {
            Amount(state, setting, labels, isInLine = fitsInLine())
        }
    }
}

/** One [slider] for each part, all of them in sight, since only together they make a colour. */
@Composable
private fun Parts(slider: @Composable (ColourPart, isInLine: Boolean) -> Unit) =
    Column(Modifier.padding(horizontal = 16.dp)) {
        val isInLine = fitsInLine()
        ColourPart.entries.forEach { slider(it, isInLine) }
    }

private fun EleaColors.track(
    range: ColourRange,
    part: ColourPart,
): List<Color> {
    val own = wheel(range.degrees, VIVID)
    return when (part) {
        ColourPart.HUE -> {
            val all = ColourRange.entries
            listOf(-1, 0, 1).map { wheel(all[(range.ordinal + it).mod(all.size)].degrees, VIVID) }
        }

        ColourPart.SATURATION -> {
            listOf(uncoloured, own)
        }

        ColourPart.LUMINANCE -> {
            listOf(dark, own, light)
        }
    }
}

private fun EleaColors.toneTrack(
    degrees: Float,
    part: ColourPart,
): List<Color> =
    when (part) {
        ColourPart.HUE -> (0..6).map { wheel(it * 60f, VIVID) }
        ColourPart.SATURATION -> listOf(uncoloured, wheel(degrees, VIVID))
        ColourPart.LUMINANCE -> listOf(dark, light)
    }

/** Where the range lies on the colour wheel. */
private val ColourRange.degrees: Float
    get() =
        when (this) {
            ColourRange.RED -> 0f
            ColourRange.ORANGE -> 30f
            ColourRange.YELLOW -> 60f
            ColourRange.GREEN -> 120f
            ColourRange.AQUA -> 180f
            ColourRange.BLUE -> 240f
            ColourRange.PURPLE -> 270f
            ColourRange.MAGENTA -> 300f
        }

internal val Section.label: Int
    @StringRes
    get() =
        when (this) {
            Section.CURVES -> R.string.edit_curve
            Section.RANGES -> R.string.edit_ranges
            Section.GRADING -> R.string.edit_grading
        }

internal val ColourRange.label: Int
    @StringRes
    get() =
        when (this) {
            ColourRange.RED -> R.string.edit_range_red
            ColourRange.ORANGE -> R.string.edit_range_orange
            ColourRange.YELLOW -> R.string.edit_range_yellow
            ColourRange.GREEN -> R.string.edit_range_green
            ColourRange.AQUA -> R.string.edit_range_aqua
            ColourRange.BLUE -> R.string.edit_range_blue
            ColourRange.PURPLE -> R.string.edit_range_purple
            ColourRange.MAGENTA -> R.string.edit_range_magenta
        }

private val Tone.label: Int
    @StringRes
    get() =
        when (this) {
            Tone.SHADOWS -> R.string.edit_tone_shadows
            Tone.MIDTONES -> R.string.edit_tone_midtones
            Tone.HIGHLIGHTS -> R.string.edit_tone_highlights
            Tone.ALL -> R.string.edit_tone_global
        }
