package elea.android.ui.components

import androidx.compose.material3.RangeSliderState
import androidx.compose.material3.SliderState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember

/** Of a slider that stands at [value] and nowhere else: a finger moves it only by what the change of that makes of it. */
@Composable
internal fun rememberSliderPlace(
    value: Float,
    range: ClosedFloatingPointRange<Float>,
): SliderState = remember(range) { SliderState(value, trackRange = range) }.also { it.value = value }

/** Moves both ends. One goes no further than the other is, so the one that makes room goes first. */
internal fun RangeSliderState.moveTo(
    low: Float,
    high: Float,
) {
    if (low > endValue) {
        endValue = high
        startValue = low
    } else {
        startValue = low
        endValue = high
    }
}
