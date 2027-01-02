package elea.android.ui.components

import androidx.compose.material3.RangeSliderState
import org.junit.Assert.assertEquals
import org.junit.Test

class SliderPlaceTest {
    @Test
    fun `both ends get to where they are to be, wherever they were`() {
        val ranges = listOf(0f to 20f, 30f to 90f, 5f to 10f, 10f to 10f, 0f to 100f)
        for ((from, to) in ranges.flatMap { from -> ranges.map { from to it } }) {
            val state = RangeSliderState(from.first, from.second, trackRange = 0f..100f)
            state.moveTo(to.first, to.second)
            assertEquals("from $from", to, state.startValue to state.endValue)
        }
    }
}
