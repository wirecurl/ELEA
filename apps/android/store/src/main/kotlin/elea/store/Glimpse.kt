package elea.store

import androidx.sqlite.SQLiteConnection
import java.time.LocalDate
import kotlin.random.Random

/** What a day has to show at a glance: its [memories], the latest year first, or [instead] of any one other entry. */
public data class Glimpse(
    val memories: List<Memory>,
    /** Null as well in an empty library. */
    val instead: Highlight?,
)

/** An entry that stands for the whole library: one of the favourites, or the latest when there are none. */
public data class Highlight(
    val cover: Cover,
    val day: LocalDate,
    val isFavourite: Boolean,
)

internal fun readGlimpse(
    connection: SQLiteConnection,
    day: LocalDate,
): Glimpse {
    val memories = readMemories(connection, day, Scope.ALL)
    return Glimpse(memories, if (memories.isEmpty()) readHighlight(connection, day) else null)
}

/** Another favourite each day, which is the same all day long, also when others are added or taken away. */
private fun readHighlight(
    connection: SQLiteConnection,
    day: LocalDate,
): Highlight? {
    val favourites = readTimeline(connection, TimelineView.FAVOURITES)
    val chosen =
        (0 until favourites.size).minByOrNull { Random(favourites.key(it) * SPREAD + day.toEpochDay()).nextLong() }
    if (chosen != null) return highlightOf(favourites, chosen)
    return readLatest(connection).takeIf { it.size > 0 }?.let { highlightOf(it, 0) }
}

/** Keeps the days of one entry from being those of the next. */
private const val SPREAD = 1_000_003L

private fun highlightOf(
    timeline: Timeline,
    index: Int,
) = Highlight(coverAt(timeline, index), dayOf(timeline.takenAt(index)), timeline.isFavourite(index))

/** The timeline of the library cut short after its first entries. */
private fun readLatest(connection: SQLiteConnection): Timeline {
    val assets =
        selectStacked(timelineColumns(STACKED_PHOTOS), shownIn(TimelineView.LIBRARY, Scope.ALL)) +
            "ORDER BY a.taken_at DESC, a.id DESC LIMIT 1"
    val rows = TimelineRows(capacity = 2)
    connection.prepare(assets).use { asset ->
        asset.bind(sharedLibrary(connection))
        connection.prepare("${phoneTimeline()} LIMIT 1").use { rows.addByTime(asset, it) }
    }
    return rows.timeline(emptyMap(), oldestFirst = false)
}
