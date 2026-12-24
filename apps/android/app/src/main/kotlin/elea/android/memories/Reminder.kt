package elea.android.memories

import java.time.Instant
import java.time.LocalDate
import java.time.LocalTime
import java.time.ZonedDateTime

/** Whether and when the user wants to be told of the memories of a day, and how far that has come. */
internal data class Reminder(
    val isOn: Boolean = false,
    val time: LocalTime = LocalTime.of(9, 0),
    /** When [isOn] or [time] was chosen: a time of day that was past by then counts from the next day on. */
    val chosenAt: Instant = Instant.EPOCH,
    /**
     * The days whose memories the user was told of or has opened, the last one first. Several, since a clock that is set
     * or a flight can bring one of them back.
     */
    val done: List<LocalDate> = emptyList(),
    /** Whether the user has turned it on before or declined the offer to. */
    val isAnswered: Boolean = false,
) {
    fun with(done: LocalDate): Reminder = copy(done = (listOf(done) + (this.done - done)).take(MOST_DONE))

    /**
     * When the user is told next, by the clock that shows [now]; one that is past means at once, as when the phone was
     * off by then. Null while it is off.
     */
    fun due(now: ZonedDateTime): ZonedDateTime? {
        if (!isOn) return null
        return generateSequence(now.toLocalDate()) { it.plusDays(1) }
            .filter { it !in done }
            .map { it.atTime(time).atZone(now.zone) }
            .first { chosenAt < it.toInstant() || chosenAt > now.toInstant() }
    }

    private companion object {
        const val MOST_DONE = 7
    }
}
