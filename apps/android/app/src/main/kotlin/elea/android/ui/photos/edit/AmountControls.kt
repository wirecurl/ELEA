package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.IconSwitch
import elea.android.ui.components.rememberSliderPlace
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaTheme
import elea.engine.Adjustable
import elea.engine.Balance
import elea.engine.ColourPart
import elea.engine.RangePart
import elea.engine.Section
import elea.engine.Setting
import elea.engine.TonePart
import elea.store.REFINING_SINCE
import kotlin.math.abs
import kotlin.math.min
import kotlin.math.roundToInt

internal val LIGHT =
    listOf(
        Setting.EXPOSURE,
        Setting.CONTRAST,
        Setting.HIGHLIGHTS,
        Setting.SHADOWS,
        Setting.WHITES,
        Setting.BLACKS,
        Setting.EVEN_LIGHT,
    )
internal val LIGHT_SECTIONS = listOf(Section.CURVES)
internal val COLOUR = listOf(Setting.TEMPERATURE, Setting.TINT, Setting.VIBRANCE, Setting.SATURATION)
internal val COLOUR_SECTIONS = listOf(Section.RANGES, Section.GRADING)

/** From which level of [elea.store.Library.serverEditing] on a server draws each. */
private val DETAIL =
    listOf(
        Setting.TEXTURE to 1,
        Setting.CLARITY to 1,
        Setting.DEHAZE to 1,
        Setting.SHARPNESS to REFINING_SINCE,
        Setting.NOISE to REFINING_SINCE,
        Setting.COLOUR_NOISE to REFINING_SINCE,
        Setting.VIGNETTE to 1,
        Setting.GRAIN to 2,
    )

internal fun detailOn(level: Int): List<Setting> = DETAIL.filter { (_, since) -> level >= since }.map { it.first }

/** What more there is to a setting that says how strong something is, and how that is called. */
private class ShapeOf(
    @StringRes val name: Int,
    val settings: List<Setting>,
)

private val SHAPES =
    mapOf(
        Setting.SHARPNESS to ShapeOf(R.string.edit_sharpness_shape, SHAPE_OF_SHARPNESS),
        Setting.VIGNETTE to ShapeOf(R.string.edit_vignette_shape, SHAPE_OF_VIGNETTE),
        Setting.GRAIN to ShapeOf(R.string.edit_grain_shape, SHAPE_OF_GRAIN),
    )

/** The numbers and sections among the controls of an editor, and which of them is [chosen]: one of either. */
@Immutable
internal class Offered(
    val settings: List<Setting>,
    val sections: List<Section>,
    chosen: Enum<*>?,
    /** What finds the temperature and the tint, where those are offered. */
    val white: PhotoPicker<Balance>? = null,
    /** What changes the colour ranges by the photo, where those are offered. */
    val ranges: RangeTool? = null,
) {
    val chosen: Enum<*> = chosen?.takeIf { it in settings || it in sections } ?: settings.first()
}

/**
 * One slider for the setting that is chosen below it, or the controls of the section. It [is in line][isInLine] with its
 * name where the photo gets the room.
 */
@Composable
internal fun ChosenAmount(
    state: EditorState,
    offered: Offered,
    onChoose: (Enum<*>) -> Unit,
    labels: Labels,
    isInLine: Boolean,
    modifier: Modifier = Modifier,
) {
    val (settings, sections, chosen) = Triple(offered.settings, offered.sections, offered.chosen)
    Column(modifier, Arrangement.spacedBy(if (isInLine) 0.dp else 8.dp)) {
        // What is chosen among stays in sight, however large the text makes the controls.
        Box(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState())) {
            when (chosen) {
                is Section -> {
                    SectionControls(state, chosen, labels, scrolls = false, offered.ranges)
                }

                is Setting -> {
                    Amounts(
                        state,
                        chosen,
                        labels,
                        Modifier.padding(horizontal = 24.dp),
                        isInLine,
                        white = offered.white,
                    )
                }
            }
        }
        Row(
            Modifier
                .fillMaxWidth()
                .horizontalScroll(rememberScrollState())
                .padding(horizontal = 16.dp)
                .selectableGroup(),
            Arrangement.spacedBy(8.dp),
        ) {
            settings.forEach { setting ->
                val name = stringResource(setting.label)
                val value = state.colour[setting]
                // That of the chosen one stands above the slider, and here would move the others while it changes.
                val told = if (value == setting.neutral || setting == chosen) "" else labels.amount(setting, value)
                FilterChip(
                    selected = setting == chosen,
                    onClick = { onChoose(setting) },
                    label = { Text("$name $told".trim(), maxLines = 1) },
                )
            }
            sections.forEach { section ->
                FilterChip(
                    selected = section == chosen,
                    onClick = { onChoose(section) },
                    label = { Text(stringResource(section.label), maxLines = 1) },
                )
            }
        }
    }
}

/** Whether names beside their sliders leave those enough of the line. */
@Composable
internal fun fitsInLine(): Boolean = LocalDensity.current.fontScale <= 1.15f

/** A slider for each setting and then the sections, where there is room for them. Touched, a setting is chosen. */
@Composable
internal fun Amounts(
    state: EditorState,
    offered: Offered,
    onChoose: (Enum<*>) -> Unit,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    val choose by rememberUpdatedState(onChoose)
    Column(modifier) {
        val isInLine = fitsInLine()
        Column(Modifier.padding(horizontal = 16.dp)) {
            offered.settings.forEach { setting ->
                val touched =
                    Modifier.pointerInput(setting) {
                        awaitEachGesture {
                            awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial)
                            choose(setting)
                        }
                    }
                Amounts(state, setting, labels, touched, isInLine, isChosen = setting == offered.chosen, offered.white)
            }
        }
        offered.sections.forEach { section ->
            Text(
                stringResource(section.label),
                Modifier.padding(start = 16.dp, top = 16.dp, end = 16.dp).semantics { heading() },
                style = MaterialTheme.typography.titleSmall,
            )
            SectionControls(state, section, labels, scrolls = true, offered.ranges)
        }
    }
}

/**
 * The slider of a [setting], and behind a small icon what shape it has if it has one, or beside the temperature what
 * takes that from the photo, too.
 */
@Composable
internal fun Amounts(
    state: EditorState,
    setting: Setting,
    labels: Labels,
    modifier: Modifier = Modifier,
    isInLine: Boolean = false,
    isChosen: Boolean = false,
    white: PhotoPicker<Balance>? = null,
) {
    val shape =
        SHAPES[setting] ?: return Amount(state, setting, labels, modifier, isInLine, isChosen = isChosen) {
            if (white != null && setting == Setting.TEMPERATURE) {
                IconSwitch(
                    R.drawable.lucide_pipette,
                    stringResource(R.string.edit_white_pick),
                    white.isOn,
                    onChange = white::turn,
                )
            }
        }
    Column(modifier) {
        var showsShape by rememberSaveable(setting) { mutableStateOf(false) }
        Amount(state, setting, labels, isInLine = isInLine, isChosen = isChosen) {
            IconSwitch(R.drawable.lucide_sliders_horizontal, stringResource(shape.name), showsShape) { showsShape = it }
        }
        AnimatedVisibility(showsShape) {
            Column {
                // Without any of it there is no shape to see.
                val enabled = state.colour[setting] != 0.0
                shape.settings.forEach { Amount(state, it, labels, isInLine = fitsInLine(), enabled = enabled) }
            }
        }
    }
}

@Composable
internal fun Amount(
    state: EditorState,
    setting: Adjustable,
    labels: Labels,
    modifier: Modifier = Modifier,
    isInLine: Boolean = false,
    track: List<Color>? = (setting as? Setting)?.track(),
    enabled: Boolean = true,
    isChosen: Boolean = false,
    beside: @Composable () -> Unit = {},
) = AmountSlider(state, dialOf(state, setting, labels), modifier, isInLine, enabled, track, isChosen, beside)

/** Steps from one mark on a slider to the next: a finger feels that it moves, and no humming. */
private const val STEPS_A_MARK = 5

/** The hue of a tone goes all the way round. */
internal val Adjustable.mark: Double
    get() = if (this is TonePart && part == ColourPart.HUE) 15.0 else step * STEPS_A_MARK

/** A number between the ends of a [range], as the user reads it and in whole steps from [neutral], with its [marks]. */
@Immutable
internal class Amount(
    val value: Double,
    val told: String,
    val range: ClosedFloatingPointRange<Double>,
    val step: Double,
    val neutral: Double = 0.0,
    mark: Double = step * STEPS_A_MARK,
) {
    val marks = Marks(range, mark, neutral)

    fun stepAt(place: Float): Double = (place / step).roundToInt() * step
}

/** What is on a slider. Only a finger feels its marks, not what else moves it, such as a screen reader. */
private class Finger {
    var isDown = false

    /** What it last set, which may not show yet. */
    var last: Double? = null

    fun lift() {
        isDown = false
        last = null
    }
}

/**
 * The name of a [dial] and its value, which is a button that sets it back, over its slider or with that [isInLine]. Two
 * taps on the slider set it back too. The colours of the [track] show what the places on it stand for. The one that a
 * swipe over the photo turns [is chosen][isChosen]. What belongs to it stands [beside] the name.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun AmountSlider(
    state: EditorState,
    dial: Dial,
    modifier: Modifier = Modifier,
    isInLine: Boolean = false,
    enabled: Boolean = true,
    track: List<Color>? = null,
    isChosen: Boolean = false,
    beside: @Composable () -> Unit = {},
) {
    val (name, amount, change) = Triple(dial.name, dial.amount, dial.change)
    val back = stringResource(R.string.edit_neutral, name)
    val (value, neutral) = amount.value to amount.neutral
    val haptics = LocalHapticFeedback.current
    val finger = remember(state) { Finger() }
    val reset = { state.change(change(neutral)) }
    val title: @Composable () -> Unit = { SliderTitle(name, isChosen) }
    val number: @Composable () -> Unit = {
        SliderNumber(amount.told, back, enabled = enabled && value != neutral, reset)
    }
    val slider: @Composable () -> Unit = {
        Slider(
            rememberSliderPlace(value.toFloat(), amount.range.run { start.toFloat()..endInclusive.toFloat() }),
            onValueChange = { place ->
                val next = amount.stepAt(place)
                if (finger.isDown) {
                    amount.marks.tick(finger.last ?: value, next)?.let(haptics::performHapticFeedback)
                    finger.last = next
                }
                state.begin()
                state.show(change(next))
            },
            Modifier
                .systemGestureExclusion()
                .touched(state, finger, enabled, reset)
                .semantics {
                    contentDescription = name
                    stateDescription = amount.told
                    customActions =
                        listOf(
                            CustomAccessibilityAction(back) {
                                reset()
                                true
                            },
                        )
                },
            enabled = enabled,
            onValueChangeFinished = {
                state.end()
                finger.lift()
            },
            track = { slider -> Track(track, slider, enabled) },
        )
    }
    SliderLayout(title, number, slider, isInLine, modifier, beside)
}

/** The name of a slider, which that says itself to a screen reader. A swipe over the photo turns the chosen one. */
@Composable
internal fun SliderTitle(
    name: String,
    isChosen: Boolean,
) = Text(
    name,
    Modifier.semantics { hideFromAccessibility() },
    color = if (isChosen) MaterialTheme.colorScheme.primary else Color.Unspecified,
    // In one line with its slider there is less room than the longest German names need.
    style = MaterialTheme.typography.labelLarge.copy(hyphens = Hyphens.Auto),
)

/** The value of a slider as it is [told], which sets it [back] when it is tapped. */
@Composable
internal fun SliderNumber(
    told: String,
    back: String,
    enabled: Boolean,
    onReset: () -> Unit,
) = TextButton(onReset, Modifier.semantics { contentDescription = back }, enabled = enabled) {
    Text(told, maxLines = 1, style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"))
}

/** The least width for a slider in one line with its name. */
private val LineWidth = 320.dp

/** By how much the text of a button stands back from its edge, which is where a slider ends. */
private val ButtonInset = 12.dp

/**
 * A [slider] below its [title] and [number], or between them if it [is to be in line][isInLine] and there is room. What
 * is [beside] the title keeps its size: in one line a long title breaks and the slider begins later, above the slider it
 * gets a line of its own.
 */
@Composable
internal fun SliderLayout(
    title: @Composable () -> Unit,
    number: @Composable () -> Unit,
    slider: @Composable () -> Unit,
    isInLine: Boolean,
    modifier: Modifier,
    beside: @Composable () -> Unit = {},
) = Layout(
    {
        title()
        Box { beside() }
        number()
        slider()
    },
    modifier,
) { (title, beside, number, slider), room ->
    val free = room.copy(minWidth = 0, minHeight = 0)
    val width = room.maxWidth
    val icon = beside.measure(free)
    if (isInLine && width >= LineWidth.roundToPx()) {
        val column = (104.dp * fontScale).roundToPx()
        val name = title.measure(free.copy(maxWidth = column))
        val told = number.measure(Constraints.fixedWidth((72.dp * fontScale).roundToPx()))
        val start = maxOf(column, name.width + icon.width)
        val bar = slider.measure(Constraints.fixedWidth(width - start - told.width))
        val height = maxOf(name.height, icon.height, told.height, bar.height)
        layout(width, height) {
            name.placeRelative(0, (height - name.height) / 2)
            icon.placeRelative(name.width, (height - icon.height) / 2)
            bar.placeRelative(start, (height - bar.height) / 2)
            told.placeRelative(width - told.width, (height - told.height) / 2)
        }
    } else {
        val told = number.measure(free)
        val end = width - told.width + ButtonInset.roundToPx()
        // It may reach as far into the button of the number as the text of that stands back.
        val taken = (icon.width - ButtonInset.roundToPx()).coerceAtLeast(0)
        val isApart = taken > 0 && title.maxIntrinsicWidth(Constraints.Infinity) > end - taken
        val name = title.measure(free.copy(maxWidth = (if (isApart) end else end - taken).coerceAtLeast(0)))
        val bar = slider.measure(free.copy(minWidth = width))
        val line = maxOf(name.height, told.height, if (isApart) 0 else icon.height)
        val below = if (isApart) icon.height else 0
        layout(width, line + below + bar.height) {
            name.placeRelative(0, (line - name.height) / 2)
            told.placeRelative(end, (line - told.height) / 2)
            if (isApart) {
                icon.placeRelative(width - taken, line)
            } else {
                icon.placeRelative(name.width, (line - icon.height) / 2)
            }
            bar.placeRelative(0, line + below)
        }
    }
}

/**
 * Tells the [finger] when it is on the slider. Two taps at once are a [reset], and one step together with what the first
 * of them did to [state]. The second never gets to the slider.
 */
@Composable
private fun Modifier.touched(
    state: EditorState,
    finger: Finger,
    enabled: Boolean,
    reset: () -> Unit,
): Modifier {
    val act by rememberUpdatedState(reset)
    val haptics = LocalHapticFeedback.current
    if (!enabled) return this
    return pointerInput(state, finger, haptics) {
        awaitEachGesture {
            val first = awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial)
            finger.isDown = true
            val before = state.trail
            val up = waitForUpOrCancellation(PointerEventPass.Initial)
            if (up == null) {
                awaitLift {}
                // The slider tells the end of what it did, and only of that.
                if (state.now == before.shown) finger.lift()
                return@awaitEachGesture
            }
            val reach = viewConfiguration.touchSlop
            if ((up.position - first.position).getDistance() > reach) return@awaitEachGesture
            val second =
                withTimeoutOrNull(viewConfiguration.doubleTapTimeoutMillis) {
                    awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial)
                } ?: return@awaitEachGesture
            second.consume()
            awaitLift { it.consume() }
            val shown = state.now
            state.takeBack(before)
            act()
            if (state.now != shown) haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
        }
    }
}

/** Waits until no finger is left, with [onChange] for what they do until then. */
private suspend fun AwaitPointerEventScope.awaitLift(onChange: (PointerInputChange) -> Unit) {
    do {
        val event = awaitPointerEvent(PointerEventPass.Initial)
        event.changes.forEach(onChange)
    } while (event.changes.any { it.pressed })
}

/** The [colours] that a slider goes along, or how far it is from 0. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Track(
    colours: List<Color>?,
    slider: SliderState,
    enabled: Boolean,
) {
    val ground = MaterialTheme.colorScheme.outlineVariant
    val filling = if (enabled) MaterialTheme.colorScheme.primary else ground
    if (colours != null) return Track(colours)
    Canvas(Modifier.fillMaxWidth().height(6.dp).clip(CircleShape)) {
        drawRect(ground)
        val range = slider.trackRange
        val (neutral, now) =
            listOf(0f, slider.value).map { (it - range.start) / (range.endInclusive - range.start) * size.width }
        drawRect(filling, Offset(min(neutral, now), 0f), Size(abs(now - neutral), size.height))
    }
}

@Composable
internal fun Track(colours: List<Color>) =
    Canvas(Modifier.fillMaxWidth().height(6.dp).clip(CircleShape)) { drawRect(Brush.horizontalGradient(colours)) }

@Composable
internal fun Setting.track(): List<Color>? =
    when (this) {
        Setting.TEMPERATURE -> EleaTheme.colors.run { listOf(cold, uncoloured, warm) }
        Setting.TINT -> EleaTheme.colors.run { listOf(green, uncoloured, magenta) }
        else -> null
    }

internal val ColourPart.label: Int
    @StringRes
    get() =
        when (this) {
            ColourPart.HUE -> R.string.edit_hue
            ColourPart.SATURATION -> R.string.edit_saturation
            ColourPart.LUMINANCE -> R.string.edit_luminance
        }

internal val Adjustable.label: Int
    @StringRes
    get() =
        when (this) {
            Setting.EXPOSURE -> R.string.edit_exposure
            Setting.CONTRAST -> R.string.edit_contrast
            Setting.HIGHLIGHTS -> R.string.edit_highlights
            Setting.SHADOWS -> R.string.edit_shadows
            Setting.WHITES -> R.string.edit_whites
            Setting.BLACKS -> R.string.edit_blacks
            Setting.EVEN_LIGHT -> R.string.edit_even_light
            Setting.TEMPERATURE -> R.string.edit_temperature
            Setting.TINT -> R.string.edit_tint
            Setting.VIBRANCE -> R.string.edit_vibrance
            Setting.SATURATION -> R.string.edit_saturation
            Setting.TEXTURE -> R.string.edit_texture
            Setting.CLARITY -> R.string.edit_clarity
            Setting.DEHAZE -> R.string.edit_dehaze
            Setting.SHARPNESS -> R.string.edit_sharpness
            Setting.SHARPNESS_RADIUS -> R.string.edit_sharpness_radius
            Setting.SHARPNESS_PROTECTION -> R.string.edit_sharpness_protection
            Setting.NOISE -> R.string.edit_noise
            Setting.COLOUR_NOISE -> R.string.edit_noise_colour
            Setting.VIGNETTE -> R.string.edit_vignette
            Setting.VIGNETTE_MIDPOINT -> R.string.edit_vignette_midpoint
            Setting.VIGNETTE_FEATHER -> R.string.edit_vignette_feather
            Setting.VIGNETTE_ROUNDNESS -> R.string.edit_vignette_roundness
            Setting.GRAIN -> R.string.edit_grain
            Setting.GRAIN_SIZE -> R.string.edit_grain_size
            Setting.GRAIN_ROUGHNESS -> R.string.edit_grain_roughness
            Setting.BALANCE -> R.string.edit_balance
            Setting.BLENDING -> R.string.edit_blending
            is RangePart -> part.label
            is TonePart -> part.label
        }
