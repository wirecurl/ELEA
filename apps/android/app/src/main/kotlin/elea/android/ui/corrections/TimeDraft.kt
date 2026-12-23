package elea.android.ui.corrections

import elea.store.Correction
import elea.store.Moment
import elea.store.isPlausible
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneOffset
import java.time.temporal.ChronoUnit

/** How the times of photos are corrected. */
internal enum class TimeMode {
    /** Each by the same distance, for a clock that was wrong. */
    SHIFT,

    /** One time for all. */
    SET,

    /** Another offset from UTC for the same wall clock, for a camera that was abroad. */
    OFFSET,
}

/** More days than any capture time can move. */
internal const val MOST_DAYS = 99_999

/** What the user has said so far about when photos were taken; numbers are as typed. */
internal data class TimeDraft(
    val mode: TimeMode,
    val day: LocalDate?,
    /** To the minute, as a clock is set. */
    val time: LocalTime,
    val seconds: String,
    /** The offset that comes with one time for all; null when nobody knows. */
    val offset: Int?,
    val isLater: Boolean = true,
    val days: String = "",
    val hours: String = "",
    val minutes: String = "",
    /** The offset that changes alone. */
    val otherOffset: Int?,
) {
    /** By how many seconds to shift; null when a number is none or too large. */
    private val shift: Long?
        get() {
            val days = numberIn(days, MOST_DAYS) ?: return null
            val hours = numberIn(hours, 23) ?: return null
            val minutes = numberIn(minutes, 59) ?: return null
            return ((days * 24L + hours) * 60 + minutes) * 60 * if (isLater) 1 else -1
        }

    /**
     * The correction it comes to; null while something is missing. [only] is the time of the photo if it is a single
     * one. The fraction of its second is not shown but orders the photos of a burst, so it stays while the rest does.
     */
    fun correction(only: LocalDateTime? = null): Correction.Time? =
        when (mode) {
            TimeMode.SET -> set(only)
            TimeMode.SHIFT -> shift?.let(Correction::ShiftTime)
            TimeMode.OFFSET -> otherOffset?.let(Correction::SetOffset)
        }

    private fun set(only: LocalDateTime?): Correction.Time? {
        val second = numberIn(seconds, 59) ?: return null
        val local = (day ?: return null).atTime(time.withSecond(second))
        val stays = only != null && only.truncatedTo(ChronoUnit.SECONDS) == local
        // The server has more digits than the phone may know, and with this it keeps them all.
        if (stays && offset != null) return Correction.SetOffset(offset)
        return Correction.SetTime(if (stays) only else local, offset)
    }
}

/** The whole number that [text] is, nothing being none, if it is at most [most]; else null. */
internal fun numberIn(
    text: String,
    most: Int,
): Int? = if (text.isEmpty()) 0 else text.toIntOrNull()?.takeIf { it in 0..most }

internal fun Moment.dateTime(): LocalDateTime = LocalDateTime.ofInstant(Instant.ofEpochMilli(local), ZoneOffset.UTC)

/** Where to begin with photos taken at these [moments]; a day may be known when a time is not, so noon stands in. */
internal fun draftOf(moments: List<Moment?>): TimeDraft {
    val dated = moments.filterNotNull()
    val first = dated.minByOrNull { it.local }?.dateTime()
    val offset = dated.firstOrNull()?.offsetSeconds.takeIf { offset -> dated.all { it.offsetSeconds == offset } }
    return TimeDraft(
        mode = if (moments.size == 1 || dated.isEmpty()) TimeMode.SET else TimeMode.SHIFT,
        day = first?.toLocalDate(),
        time = first?.toLocalTime()?.truncatedTo(ChronoUnit.MINUTES) ?: LocalTime.NOON,
        seconds = (first?.second ?: 0).toString().padStart(2, '0'),
        offset = offset,
        otherOffset = offset,
    )
}

/** When a photo was taken so far, null if nobody knew, and when after a correction. */
internal data class Outcome(
    val before: Moment?,
    val after: Moment,
)

/** What a correction comes to. */
internal data class TimePreview(
    /** The earliest and the latest of them; only one when there are no two. */
    val outcomes: List<Outcome>,
    /** One of the times would be before 1800 or after tomorrow. */
    val isRefused: Boolean,
    /** Everything is so already. */
    val isUnchanged: Boolean,
)

/** What [correction] makes of photos taken at these [moments], at the instant [now]. */
internal fun previewOf(
    moments: List<Moment?>,
    correction: Correction.Time,
    now: Long,
): TimePreview {
    val outcomes = moments.mapNotNull { before -> correction.of(before)?.let { Outcome(before, it) } }
    val dated = outcomes.filter { it.before != null }.sortedBy { it.before?.local }
    return TimePreview(
        outcomes = if (dated.isEmpty()) outcomes.take(1) else listOf(dated.first(), dated.last()).take(dated.size),
        isRefused = outcomes.any { it.after.local != it.before?.local && !isPlausible(it.after.local, now) },
        isUnchanged = outcomes.all { it.after == it.before },
    )
}
