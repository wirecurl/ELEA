package elea.android.ui.photos

import elea.store.AlbumEntry
import elea.store.Month
import elea.store.Timeline
import java.time.LocalDate
import java.time.YearMonth
import java.time.ZoneOffset

/** A timeline of photos by key and day in the given order, all [ratio] times as wide as high. */
internal fun timelineOf(
    vararg photos: Pair<Long, LocalDate>,
    ratio: Float = 1f,
    flags: Map<Long, Int> = emptyMap(),
    /** How many photos those stand for that are not on their own. */
    stacks: Map<Long, Int> = emptyMap(),
    oldestFirst: Boolean = false,
    /** The places among the results of a search, which have no months. */
    ranks: IntArray? = null,
    /** What there is to say of each in an album that others see or that fills itself. */
    entries: List<AlbumEntry>? = null,
): Timeline {
    val months =
        photos.withIndex().groupBy { YearMonth.from(it.value.second) }.map { (month, all) ->
            Month(month, all.first().index, all.size, emptyList(), 0)
        }
    return Timeline(
        keys = LongArray(photos.size) { photos[it].first },
        takenAt = LongArray(photos.size) { photos[it].second.toEpochMillis() },
        ratios = FloatArray(photos.size) { ratio },
        flags = ByteArray(photos.size) { (flags[photos[it].first] ?: 0).toByte() },
        durations = IntArray(photos.size) { -1 },
        thumbhashes = ByteArray(0),
        thumbhashEnds = IntArray(photos.size),
        photos = IntArray(photos.size) { stacks[photos[it].first] ?: 1 },
        months = if (ranks == null) months else emptyList(),
        oldestFirst = oldestFirst,
        ranks = ranks,
        entries = entries,
    )
}

/** Photos with the keys [keys], one a day back from the end of 2024. */
internal fun daily(keys: Iterable<Long>): Array<Pair<Long, LocalDate>> =
    keys.mapIndexed { index, key -> key to LocalDate.of(2024, 12, 31).minusDays(index.toLong()) }.toTypedArray()

internal fun LocalDate.toEpochMillis(): Long = atStartOfDay().toInstant(ZoneOffset.UTC).toEpochMilli()
