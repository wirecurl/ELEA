package elea.store

import androidx.sqlite.SQLiteConnection
import java.time.LocalDate
import java.time.Month
import java.time.MonthDay
import java.time.Year

/** What was taken in an earlier [year] on the day that is remembered. */
public data class Memory(
    val year: Int,
    /** The first and the last day it was taken on: 28 and 29 February may be one memory. */
    val firstDay: LocalDate,
    val lastDay: LocalDate,
    val count: Int,
    /** Up to three of it, favourites first, then the newest. */
    val cover: List<Cover>,
)

private const val COVER = 3
internal const val DAY: Long = 24 * 60 * 60 * 1000L

/** The memories of [day] in what the library shows of [scope], the latest year first. */
internal fun readMemories(
    connection: SQLiteConnection,
    day: LocalDate,
    scope: Scope,
): List<Memory> {
    val earliest =
        connection
            .query(
                """
                SELECT min(first) FROM (
                    SELECT min(taken_at) AS first FROM assets UNION ALL SELECT min(taken_at) FROM phone_files)
                """,
            ) { it.longOrNull(0) }
            .single() ?: return emptyList()
    return MemoryReader(connection, scope).use { reader ->
        (day.year - 1 downTo dayOf(earliest).year).mapNotNull { year ->
            reader.read(memorySpan(day, year), emptyMap()).takeIf { it.size > 0 }?.let { memoryOf(year, it) }
        }
    }
}

/** The memory of [day] in [year] as a timeline; empty when there is none. */
internal fun readMemory(
    connection: SQLiteConnection,
    day: LocalDate,
    year: Int,
    scope: Scope,
): Timeline {
    val span = memorySpan(day, year)
    val cities = HashMap<Long, String>()
    connection.query(
        "SELECT place_id, city FROM assets WHERE taken_at BETWEEN ? AND ? AND place_id IS NOT NULL",
        span.first,
        span.last,
    ) { cities[it.getLong(0)] = it.getText(1) }
    return MemoryReader(connection, scope).use { it.read(span, cities) }
}

/**
 * When in [year] what belongs to the memories of [day] was taken, as the timeline places it. That is the same day of
 * the same month. A common year remembers 29 February with the 28th, so its photos come up every year; on a 29 February
 * itself only leap years have a memory.
 */
internal fun memorySpan(
    day: LocalDate,
    year: Int,
): LongRange {
    val date = MonthDay.from(day)
    if (!date.isValidYear(year)) return LongRange.EMPTY
    val isLastOfFebruary = date == MonthDay.of(Month.FEBRUARY, 28)
    val days = if (isLastOfFebruary && !day.isLeapYear && Year.isLeap(year.toLong())) 2 else 1
    val start = date.atYear(year).toEpochDay() * DAY
    return start until start + days * DAY
}

internal fun dayOf(takenAt: Long) = LocalDate.ofEpochDay(takenAt.floorDiv(DAY))

private fun memoryOf(
    year: Int,
    taken: Timeline,
) = Memory(
    year,
    firstDay = dayOf(taken.takenAt(taken.size - 1)),
    lastDay = dayOf(taken.takenAt(0)),
    count = taken.size,
    cover =
        (0 until taken.size).sortedByDescending(taken::isFavourite).take(COVER).map { coverAt(taken, it) },
)

internal fun coverAt(
    timeline: Timeline,
    index: Int,
) = Cover(timeline.key(index), timeline.thumbhash(index), timeline.version(index))

/**
 * What the library shows of [scope] and of the parameters `?2` to `?3`, without what has no capture time: when that
 * arrived says nothing about the day it was taken. A stack is there on the day of the photo it is shown as.
 */
internal fun memoryAssets(scope: Scope): String {
    val nearby = "SELECT stack_id FROM assets WHERE taken_at BETWEEN ?2 AND ?3 AND stack_id IS NOT NULL"
    val shows = shownIn(TimelineView.LIBRARY, scope)
    return """
        ${selectStacked(timelineColumns(STACKED_PHOTOS), shows, stacks = "a.stack_id IN ($nearby)")}
            AND a.taken_at BETWEEN ?2 AND ?3 AND a.capture_source IS NOT NULL
        ORDER BY a.taken_at DESC, a.id DESC
        """
}

internal val MEMORY_FILES: String = phoneTimeline("f.taken_at BETWEEN ?1 AND ?2")

/** Reads one memory after the other, as a timeline shows it. */
private class MemoryReader(
    connection: SQLiteConnection,
    scope: Scope,
) : AutoCloseable {
    private val shared = sharedLibrary(connection)
    private val withPhone = scope != Scope.SHARED
    private val count =
        connection.prepare(
            """
            SELECT (SELECT count(*) FROM assets WHERE taken_at BETWEEN ?1 AND ?2)
                + (SELECT count(*) FROM phone_files WHERE taken_at BETWEEN ?1 AND ?2)
            """,
        )
    private val assets = connection.prepare(memoryAssets(scope))
    private val files = connection.prepare(MEMORY_FILES)

    fun read(
        span: LongRange,
        cities: Map<Long, String>,
    ): Timeline {
        count.again(span.first, span.last)
        val rows = TimelineRows(count.getLong(0).toInt())
        assets.reset()
        assets.bind(shared, span.first, span.last)
        if (withPhone) {
            files.reset()
            files.bind(span.first, span.last)
            rows.addByTime(assets, files)
        } else {
            while (assets.step()) rows.add(assets)
        }
        return rows.timeline(cities, oldestFirst = false)
    }

    override fun close() = listOf(count, assets, files).forEach { it.close() }
}
