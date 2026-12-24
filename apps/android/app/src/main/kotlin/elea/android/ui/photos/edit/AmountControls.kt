package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.waitForUpOrCancellation
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.systemGestureExclusion
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderState
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.hideFromAccessibility
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaTheme
import elea.engine.Setting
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
internal val COLOUR = listOf(Setting.TEMPERATURE, Setting.TINT, Setting.VIBRANCE, Setting.SATURATION)

/** One slider for the one of the [settings] that is chosen below it. */
@Composable
internal fun ChosenAmount(
    state: EditorState,
    settings: List<Setting>,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    var chosen by rememberSaveable(settings) { mutableStateOf(settings.first()) }
    Column(modifier, Arrangement.spacedBy(8.dp)) {
        Amount(state, chosen, labels, Modifier.padding(horizontal = 24.dp))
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
                val told = if (value == 0.0 || setting == chosen) "" else labels.amount(setting, value)
                FilterChip(
                    selected = setting == chosen,
                    onClick = { chosen = setting },
                    label = { Text("$name $told".trim(), maxLines = 1) },
                )
            }
        }
    }
}

/** A slider for each of the [settings], where there is room for them. */
@Composable
internal fun Amounts(
    state: EditorState,
    settings: List<Setting>,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    // Large names leave a slider too little of the line.
    val isInLine = LocalDensity.current.fontScale <= 1.3f
    Column(modifier.padding(horizontal = 16.dp)) { settings.forEach { Amount(state, it, labels, isInLine = isInLine) } }
}

/**
 * The name of a [setting] and its value, which is a button that sets it back, over its slider or with that [isInLine].
 * Two taps on the slider set it back too.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Amount(
    state: EditorState,
    setting: Setting,
    labels: Labels,
    modifier: Modifier = Modifier,
    isInLine: Boolean = false,
) {
    val name = stringResource(setting.label)
    val back = stringResource(R.string.edit_neutral, name)
    val value = state.colour[setting]
    val told = labels.amount(setting, value)
    val haptics = LocalHapticFeedback.current
    val reset = { state.change(state.colour.with(setting, 0.0)) }
    val title: @Composable (Modifier) -> Unit = {
        Text(name, it.semantics { hideFromAccessibility() }, style = MaterialTheme.typography.labelLarge)
    }
    val number: @Composable (Modifier) -> Unit = {
        TextButton(reset, it.semantics { contentDescription = back }, enabled = value != 0.0) {
            Text(told, maxLines = 1, style = MaterialTheme.typography.labelLarge.copy(fontFeatureSettings = "tnum"))
        }
    }
    val slider: @Composable (Modifier) -> Unit = {
        Slider(
            value = value.toFloat(),
            onValueChange = { place ->
                val next = setting.stepAt(place)
                if (next == 0.0 && value != 0.0) haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                state.begin()
                state.show(state.colour.with(setting, next))
            },
            it
                .systemGestureExclusion()
                .onDoubleTap(state, reset)
                .semantics {
                    contentDescription = name
                    stateDescription = told
                    customActions =
                        listOf(
                            CustomAccessibilityAction(back) {
                                reset()
                                true
                            },
                        )
                },
            valueRange = setting.range.run { start.toFloat()..endInclusive.toFloat() },
            onValueChangeFinished = state::end,
            track = { slider -> Track(setting, slider) },
        )
    }
    if (isInLine) {
        Row(modifier, verticalAlignment = Alignment.CenterVertically) {
            title(Modifier.width(104.dp))
            slider(Modifier.weight(1f))
            number(Modifier.width(72.dp))
        }
    } else {
        Column(modifier) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                title(Modifier.weight(1f))
                number(Modifier)
            }
            slider(Modifier)
        }
    }
}

/** The value of the slider at [place] in whole steps. */
internal fun Setting.stepAt(place: Float): Double = (place / step).roundToInt() * step

/**
 * Two taps at once are a [reset], and one step together with what the first of them did to [state]. The second never
 * gets to the slider.
 */
@Composable
private fun Modifier.onDoubleTap(
    state: EditorState,
    reset: () -> Unit,
): Modifier {
    val act by rememberUpdatedState(reset)
    return pointerInput(state) {
        awaitEachGesture {
            val first = awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial)
            val before = state.colour
            val up = waitForUpOrCancellation(PointerEventPass.Initial) ?: return@awaitEachGesture
            val reach = viewConfiguration.touchSlop
            if ((up.position - first.position).getDistance() > reach) return@awaitEachGesture
            val second =
                withTimeoutOrNull(viewConfiguration.doubleTapTimeoutMillis) {
                    awaitFirstDown(requireUnconsumed = false, PointerEventPass.Initial)
                } ?: return@awaitEachGesture
            second.consume()
            do {
                val event = awaitPointerEvent(PointerEventPass.Initial)
                event.changes.forEach { it.consume() }
            } while (event.changes.any { it.pressed })
            if (state.colour != before) state.undo()
            act()
        }
    }
}

/** What the ends of the slider stand for, or how far it is from where it changes nothing. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Track(
    setting: Setting,
    slider: SliderState,
) {
    val marks = EleaTheme.colors
    val ground = MaterialTheme.colorScheme.outlineVariant
    val filling = MaterialTheme.colorScheme.primary
    val ends =
        when (setting) {
            Setting.TEMPERATURE -> marks.cold to marks.warm
            Setting.TINT -> marks.green to marks.magenta
            else -> null
        }
    Canvas(Modifier.fillMaxWidth().height(6.dp).clip(CircleShape)) {
        if (ends != null) {
            drawRect(Brush.horizontalGradient(listOf(ends.first, marks.uncoloured, ends.second)))
        } else {
            drawRect(ground)
            val range = slider.valueRange
            val (neutral, now) =
                listOf(0f, slider.value).map { (it - range.start) / (range.endInclusive - range.start) * size.width }
            drawRect(filling, Offset(min(neutral, now), 0f), Size(abs(now - neutral), size.height))
        }
    }
}

private val Setting.label: Int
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
        }
