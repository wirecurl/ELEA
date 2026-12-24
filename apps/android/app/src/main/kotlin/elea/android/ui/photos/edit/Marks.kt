package elea.android.ui.photos.edit

import androidx.compose.runtime.Immutable
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.round

/** Numbers made of steps such as 0.05 miss their mark by less than this part of the way to the next. */
private const val HAIR = 1e-6

/** What a finger feels along a control: a mark at [every] so many from 0 on, and stronger [neutral] and the ends. */
@Immutable
internal class Marks(
    range: ClosedFloatingPointRange<Double>,
    private val every: Double,
    neutral: Double = 0.0,
) {
    private val rest = placeOf(neutral)
    private val first = placeOf(range.start)
    private val last = placeOf(range.endInclusive)

    /** In marks, and exactly on one that it only misses by rounding. */
    private fun placeOf(value: Double): Double {
        val place = value / every
        return round(place).takeIf { abs(it - place) < HAIR } ?: place
    }

    /** What the way from one number to another feels like: one thing, however many marks it passes. */
    fun tick(
        from: Double,
        to: Double,
    ): HapticFeedbackType? {
        val (before, now) = placeOf(from) to placeOf(to)
        val reaches = if (now > before) floor(now) > floor(before) else ceil(now) < ceil(before)
        val passesRest = before != rest && (before < rest) != (now < rest)
        return when {
            before == now -> null
            now == rest || passesRest -> HapticFeedbackType.SegmentTick
            now <= first || now >= last -> HapticFeedbackType.SegmentTick
            reaches -> HapticFeedbackType.SegmentFrequentTick
            else -> null
        }
    }
}
