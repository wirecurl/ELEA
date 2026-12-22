package elea.store

import androidx.sqlite.SQLiteConnection
import java.time.Instant
import java.time.YearMonth
import java.time.ZoneOffset

/** What a timeline shows of the libraries the user sees. */
public enum class TimelineView(
    internal val shown: String,
    /** Whether a photo that is in both libraries is shown once. */
    internal val once: Boolean,
) {
    LIBRARY("a.archived = 0 AND a.trashed = 0", once = true),
    FAVOURITES("a.favourite = 1 AND a.archived = 0 AND a.trashed = 0", once = true),
    ARCHIVE("a.archived = 1 AND a.trashed = 0", once = false),
    TRASH("a.trashed = 1", once = false),
}

/** A month of a timeline: [count] assets from index [first] on, with the places most of them were taken at. */
public data class Month(
    val month: YearMonth,
    val first: Int,
    val count: Int,
    val places: List<String>,
    val morePlaces: Int,
)

/**
 * Everything a timeline draws of its assets, the newest first, as the store held it at one moment. Packed in arrays,
 * since a library has a hundred thousand of them and more.
 */
public class Timeline(
    private val keys: LongArray,
    private val takenAt: LongArray,
    private val ratios: FloatArray,
    /** [VIDEO], [FAVOURITE] and [SHARED], added up. */
    private val flags: ByteArray,
    /** Milliseconds; less than none where unknown. */
    private val durations: IntArray,
    /** One after the other, each up to its place in [thumbhashEnds]. */
    private val thumbhashes: ByteArray,
    private val thumbhashEnds: IntArray,
    public val months: List<Month>,
) {
    public val size: Int get() = keys.size

    /** The store's own name of the asset, the same for as long as the store has it. */
    public fun key(index: Int): Long = keys[index]

    public fun indexOf(key: Long): Int = keys.indexOf(key)

    /** Width over height as displayed. */
    public fun ratio(index: Int): Float = ratios[index]

    /** The wall clock where it was taken, in milliseconds as if it were UTC. */
    public fun takenAt(index: Int): Long = takenAt[index]

    public fun isVideo(index: Int): Boolean = flags[index].toInt() and VIDEO != 0

    public fun isFavourite(index: Int): Boolean = flags[index].toInt() and FAVOURITE != 0

    /** Whether it is in the shared library, where every member sees it. */
    public fun isShared(index: Int): Boolean = flags[index].toInt() and SHARED != 0

    /** How long a video plays, when the server knows. */
    public fun durationMs(index: Int): Int? = durations[index].takeIf { it >= 0 }

    /** The bytes of its placeholder; null until the server has made its thumbnail. */
    public fun thumbhash(index: Int): ByteArray? {
        val start = if (index == 0) 0 else thumbhashEnds[index - 1]
        val end = thumbhashEnds[index]
        return if (start == end) null else thumbhashes.copyOfRange(start, end)
    }

    /** Changes whenever the server renders the asset anew. */
    public fun version(index: Int): Int {
        val start = if (index == 0) 0 else thumbhashEnds[index - 1]
        return versionOf(thumbhashes, start, thumbhashEnds[index])
    }

    public companion object {
        public const val VIDEO: Int = 1
        public const val FAVOURITE: Int = 2
        public const val SHARED: Int = 4
    }
}

/** The version of the renditions with this thumbhash, which the server computes from every thumbnail it makes. */
internal fun versionOf(
    thumbhash: ByteArray,
    start: Int = 0,
    end: Int = thumbhash.size,
): Int {
    var hash = -0x7ee3623b
    for (at in start until end) hash = (hash xor thumbhash[at].toInt()) * 0x01000193
    return hash
}

/** Places a month names; it counts the others. */
private const val NAMED_PLACES = 2

internal fun readTimeline(
    connection: SQLiteConnection,
    view: TimelineView,
): Timeline {
    val shared = connection.query("SELECT id FROM libraries WHERE kind = 'shared'") { it.getText(0) }.firstOrNull()
    // Shown once: a personal asset steps back while the shared library shows its file.
    val once =
        """
        AND (a.library_id = ?1 OR NOT EXISTS (
            SELECT 1 FROM resources p JOIN resources r ON r.sha256 = p.sha256 JOIN assets s ON s.key = r.asset_key
            WHERE p.id = a.primary_resource_id AND s.library_id = ?1 AND s.archived = 0 AND s.trashed = 0))
        """
    val dedupes = view.once && shared != null
    val sql =
        """
        SELECT a.key, a.taken_at, a.width, a.height,
            a.is_video * ${Timeline.VIDEO} + a.favourite * ${Timeline.FAVOURITE} + (a.library_id IS ?1) * ${Timeline.SHARED},
            ifnull(a.duration_ms, -1), a.thumbhash, ifnull(a.place_id, -1)
        FROM assets a WHERE ${view.shown} ${if (dedupes) once else ""}
        ORDER BY a.taken_at DESC, a.id DESC
        """
    val capacity = connection.query("SELECT count(*) FROM assets") { it.getLong(0).toInt() }.single()
    val rows = TimelineRows(capacity)
    connection.prepare(sql).use { row ->
        row.bind(shared)
        while (row.step()) {
            val width = row.getLong(2)
            val height = row.getLong(3)
            rows.add(
                key = row.getLong(0),
                takenAt = row.getLong(1),
                ratio = if (width > 0 && height > 0) width.toFloat() / height else 1f,
                flags = row.getLong(4).toInt(),
                durationMs = row.getLong(5).coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
                thumbhash = if (row.isNull(6)) null else row.getBlob(6),
                place = row.getLong(7),
            )
        }
    }
    val cities = HashMap<Long, String>()
    connection.query("SELECT DISTINCT place_id, city FROM assets WHERE place_id IS NOT NULL") {
        cities[it.getLong(0)] = it.getText(1)
    }
    return rows.timeline(cities)
}

/** Gathers the rows of a timeline, the newest first, and the months they fall into. */
private class TimelineRows(
    capacity: Int,
) {
    private val keys = LongArray(capacity)
    private val takenAt = LongArray(capacity)
    private val ratios = FloatArray(capacity)
    private val flags = ByteArray(capacity)
    private val durations = IntArray(capacity)
    private var thumbhashes = ByteArray(capacity * 25)
    private val thumbhashEnds = IntArray(capacity)
    private var size = 0

    private class Gathered(
        val month: YearMonth,
        val first: Int,
        val places: HashMap<Long, Int>,
    )

    private val months = ArrayList<Gathered>()
    private var monthStart = Long.MAX_VALUE

    fun add(
        key: Long,
        takenAt: Long,
        ratio: Float,
        flags: Int,
        durationMs: Int,
        thumbhash: ByteArray?,
        place: Long,
    ) {
        if (takenAt < monthStart || months.isEmpty()) {
            val month = YearMonth.from(Instant.ofEpochMilli(takenAt).atOffset(ZoneOffset.UTC))
            monthStart =
                month
                    .atDay(1)
                    .atStartOfDay()
                    .toInstant(ZoneOffset.UTC)
                    .toEpochMilli()
            months += Gathered(month, size, HashMap())
        }
        if (place >= 0) months.last().places.merge(place, 1, Int::plus)
        keys[size] = key
        this.takenAt[size] = takenAt
        ratios[size] = ratio
        this.flags[size] = flags.toByte()
        durations[size] = durationMs
        val start = if (size == 0) 0 else thumbhashEnds[size - 1]
        val end = start + (thumbhash?.size ?: 0)
        if (end > thumbhashes.size) thumbhashes = thumbhashes.copyOf(maxOf(end, thumbhashes.size * 2))
        thumbhash?.copyInto(thumbhashes, start)
        thumbhashEnds[size] = end
        size += 1
    }

    fun timeline(cities: Map<Long, String>) =
        Timeline(
            keys.copyOf(size),
            takenAt.copyOf(size),
            ratios.copyOf(size),
            flags.copyOf(size),
            durations.copyOf(size),
            thumbhashes.copyOf(if (size == 0) 0 else thumbhashEnds[size - 1]),
            thumbhashEnds.copyOf(size),
            months.mapIndexed { index, month -> finished(month, months.getOrNull(index + 1)?.first ?: size, cities) },
        )

    private fun finished(
        month: Gathered,
        end: Int,
        cities: Map<Long, String>,
    ): Month {
        // Places of one name, such as the parts of a region, count as one.
        val counts = HashMap<String, Int>()
        month.places.forEach { (place, count) -> cities[place]?.let { counts.merge(it, count, Int::plus) } }
        val named =
            counts.entries
                .sortedWith(compareByDescending<Map.Entry<String, Int>> { it.value }.thenBy { it.key })
                .map { it.key }
        return Month(
            month.month,
            month.first,
            end - month.first,
            named.take(NAMED_PLACES),
            (named.size - NAMED_PLACES).coerceAtLeast(0),
        )
    }
}
