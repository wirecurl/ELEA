package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement
import java.time.Instant
import java.time.YearMonth
import java.time.ZoneOffset

/** What a timeline shows of the libraries the user sees. */
public sealed class TimelineView(
    /** Whether what belongs together is shown once: a photo that is in both libraries, the photos of a stack. */
    internal val once: Boolean,
) {
    /** The condition for an asset, by its [alias] in SQL. */
    internal abstract fun shown(alias: String): String

    public data object LIBRARY : TimelineView(once = true) {
        override fun shown(alias: String): String = "$alias.archived = 0 AND $alias.trashed = 0"
    }

    public data object FAVOURITES : TimelineView(once = true) {
        override fun shown(alias: String): String = "$alias.favourite = 1 AND ${LIBRARY.shown(alias)}"
    }

    public data object ARCHIVE : TimelineView(once = true) {
        override fun shown(alias: String): String = "$alias.archived = 1 AND $alias.trashed = 0"
    }

    public data object TRASH : TimelineView(once = false) {
        override fun shown(alias: String): String = "$alias.trashed = 1"
    }

    /** The album with this id. */
    public data class Album(
        val id: String,
        val order: AlbumOrder = AlbumOrder.OLDEST,
    ) : TimelineView(once = false) {
        override fun shown(alias: String): String = "$alias.trashed = 0 AND $alias.id IN (${entryIds("?2")})"
    }
}

/**
 * What photos have in common that are shown apart from the others: the place, the people, a trip, a
 * collection, stars, keywords or all of it.
 */
public data class Subject(
    /** The id of the place where they were taken; null for any. */
    val place: Long? = null,
    /** The ids of people of one library, all of whom each of the photos shows. */
    val people: List<String> = emptyList(),
    /** What belongs there is told by the server, so the store has to know all about it: see [Collections.all]. */
    val collection: PhotoCollection? = null,
    /** The id of a trip, which holds what each person took in their part of it. */
    val trip: String? = null,
    val labels: LabelFilter = LabelFilter.ANY,
) {
    /**
     * The condition for an asset, by its [alias] in SQL; `?3` is the place, `?5` lists the people, `?6` is the trip and
     * `?7` lists the keywords.
     */
    internal fun shown(alias: String): String =
        listOfNotNull(
            "$alias.place_id = ?3".takeIf { place != null },
            """
            $alias.id IN (SELECT asset_id FROM faces WHERE person_id IN (SELECT value FROM json_each(?5))
                GROUP BY asset_id HAVING count(DISTINCT person_id) = json_array_length(?5))
            AND $alias.library_id IN (SELECT library_id FROM ($PEOPLE) WHERE id IN (SELECT value FROM json_each(?5)))
            """.takeIf {
                people.isNotEmpty()
            },
            ofTrip(alias).takeIf { trip != null },
            collection?.shown(alias),
            labels.matches(alias),
        ).joinToString("") { " AND $it" }

    /** Counts no less than the assets it leaves, in SQL. */
    internal val atMost: String
        get() =
            when {
                people.isNotEmpty() -> "SELECT count(*) FROM faces WHERE person_id IN (SELECT value FROM json_each(?5))"
                place != null -> "SELECT count(*) FROM assets WHERE place_id = ?3"
                trip != null -> "SELECT count(*) FROM assets WHERE taken_at BETWEEN $TRIP_SPAN"
                else -> "SELECT count(*) FROM assets"
            }

    /** Binds what [shown] refers to in the [statement] of the [connection]. */
    internal fun bindTo(
        statement: SQLiteStatement,
        connection: SQLiteConnection,
    ) {
        bindMost(statement)
        if (labels.keywords.isNotEmpty()) statement.bindText(7, labels.spellings(connection))
    }

    /** Binds what [atMost] refers to in the [statement]. */
    internal fun bindMost(statement: SQLiteStatement) {
        place?.let { statement.bindLong(3, it) }
        if (people.isNotEmpty()) statement.bindText(5, jsonOf(people))
        trip?.let { statement.bindText(6, it) }
    }

    public companion object {
        /** All there is. */
        public val ANY: Subject = Subject()
    }
}

/** What the months of a timeline go by. */
public enum class PlacedBy {
    /** When it was taken or, when that is unknown, when it arrived. */
    TAKEN,

    /** When it arrived. */
    ADDED,

    /** When the user last edited it. */
    EDITED,
}

/** A month of a timeline: [count] assets from index [first] on, with the places most of them were taken at. */
public data class Month(
    val month: YearMonth,
    val first: Int,
    val count: Int,
    val places: List<CityName>,
    val morePlaces: Int,
)

/** Until when something is in the trash. */
public data class Expiry(
    /** When it is deleted for good; null before the server has told how long it keeps things. */
    val at: Long?,
    /** Who else put it there; null if that was the user. */
    val by: String?,
)

/** Which of the libraries the user sees. */
public enum class Scope(
    /** As the server calls it. */
    public val key: String,
) {
    ALL("all"),
    PERSONAL("personal"),
    SHARED("shared"),
}

/**
 * Everything a timeline draws of its assets, the newest first unless it is [oldestFirst], as the store held it at one
 * moment. Packed in arrays, since a library has a hundred thousand of them and more. What a search found and an album by
 * when things came into it are timelines as well, in the order of their [ranks] and without months.
 */
public class Timeline(
    private val keys: LongArray,
    private val takenAt: LongArray,
    private val ratios: FloatArray,
    /** [VIDEO], [FAVOURITE], [SHARED], [ARCHIVED], [FOREIGN], [PHONE], [LIVE] and [RAW], added up. */
    private val flags: ByteArray,
    /** Milliseconds; less than none where unknown. */
    private val durations: IntArray,
    /** One after the other, each up to its place in [thumbhashEnds]; for a file of the phone what tells its edits apart. */
    private val thumbhashes: ByteArray,
    private val thumbhashEnds: IntArray,
    /** How many photos each stands for, as a stack does. */
    private val photos: IntArray,
    public val months: List<Month>,
    public val oldestFirst: Boolean = false,
    /** The place of each among the results of a search. */
    private val ranks: IntArray? = null,
    /** Of what is in the trash, null for anything else among it. */
    private val expiries: List<Expiry?>? = null,
    /** Of what is in an album that others see or that fills itself. */
    private val entries: List<AlbumEntry>? = null,
    /** What the [months] go by. */
    public val placedBy: PlacedBy = PlacedBy.TAKEN,
    /** When each was [PlacedBy], unless that is when it was taken. */
    private val placedAt: LongArray? = null,
) {
    public val size: Int get() = keys.size

    /** The store's own name of the entry, the same for as long as the store has it and when the server gets the file. */
    public fun key(index: Int): Long = keys[index]

    public fun indexOf(key: Long): Int = keys.indexOf(key)

    /** Whether it is in an order of its own instead of by time and month. */
    public val isRanked: Boolean get() = ranks != null

    /**
     * What it is sorted by, the greatest first or, when it is [oldestFirst], the least: the place of an asset that is
     * gone lies between the others.
     */
    public fun order(index: Int): Long = ranks?.let { -it[index].toLong() } ?: (placedAt ?: takenAt)[index]

    /** Width over height as displayed. */
    public fun ratio(index: Int): Float = ratios[index]

    /** The wall clock where it was taken, in milliseconds as if it were UTC. */
    public fun takenAt(index: Int): Long = takenAt[index]

    public fun isVideo(index: Int): Boolean = flags[index].toInt() and VIDEO != 0

    public fun isFavourite(index: Int): Boolean = flags[index].toInt() and FAVOURITE != 0

    /** Whether it is in the shared library, where every member sees it. */
    public fun isShared(index: Int): Boolean = flags[index].toInt() and SHARED != 0

    public fun isArchived(index: Int): Boolean = flags[index].toInt() and ARCHIVED != 0

    /** Whether someone else added it, who alone can take it out of the shared library. */
    public fun isForeign(index: Int): Boolean = flags[index].toInt() and FOREIGN != 0

    /** Whether it is a file of the phone that the server does not have. */
    public fun isOnlyOnPhone(index: Int): Boolean = flags[index].toInt() and PHONE != 0

    /** Whether it is a photo with motion. */
    public fun isLive(index: Int): Boolean = flags[index].toInt() and LIVE != 0

    /** Whether one of its files is a camera's RAW. */
    public fun isRaw(index: Int): Boolean = flags[index].toInt() and RAW != 0

    /** How many photos it stands for: more than one if it is a stack. */
    public fun photos(index: Int): Int = photos[index]

    /** Null unless it is in the trash. */
    public fun expiry(index: Int): Expiry? = expiries?.get(index)

    /** Null unless it is in an album that others see or that fills itself. */
    public fun entry(index: Int): AlbumEntry? = entries?.get(index)

    /** Whether the user sees it through this album alone: it is in no library of theirs, where nothing is known of it. */
    public fun isOnlyInAlbum(index: Int): Boolean = keys[index] >= ALBUM_KEYS

    /** How long a video plays, when the server knows. */
    public fun durationMs(index: Int): Int? = durations[index].takeIf { it >= 0 }

    /** The bytes of its placeholder; null until the server has made its thumbnail. */
    public fun thumbhash(index: Int): ByteArray? {
        val start = if (index == 0) 0 else thumbhashEnds[index - 1]
        val end = thumbhashEnds[index]
        return if (start == end || isOnlyOnPhone(index)) null else thumbhashes.copyOfRange(start, end)
    }

    /** Changes whenever the server renders the asset anew, or the file on the phone is edited. */
    public fun version(index: Int): Int {
        val start = if (index == 0) 0 else thumbhashEnds[index - 1]
        return versionOf(thumbhashes, start, thumbhashEnds[index])
    }

    public companion object {
        public const val VIDEO: Int = 1
        public const val FAVOURITE: Int = 2
        public const val SHARED: Int = 4
        public const val ARCHIVED: Int = 8
        public const val FOREIGN: Int = 16
        public const val PHONE: Int = 32
        public const val LIVE: Int = 64
        public const val RAW: Int = 128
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

internal fun sharedLibrary(connection: SQLiteConnection): String? =
    connection.query("SELECT id FROM libraries WHERE kind = 'shared'") { it.getText(0) }.firstOrNull()

/** The user whose store this is, in SQL: the one member of the personal library. */
internal const val OWNER =
    """
    SELECT m.user_id FROM library_members m JOIN libraries p ON p.id = m.library_id WHERE p.kind = 'personal'
    """

/** The condition for being in [scope]; `?1` is the shared library, null without one. */
internal fun within(scope: Scope): String =
    when (scope) {
        Scope.ALL -> ""
        Scope.PERSONAL -> "AND a.library_id IS NOT ?1"
        Scope.SHARED -> "AND a.library_id = ?1"
    }

/**
 * The condition for what [view] shows of [scope] about the [subject], before any stack is shown as one. `?1` is the shared
 * library, null without one, and `?2` an album.
 */
internal fun shownIn(
    view: TimelineView,
    scope: Scope,
    subject: Subject = Subject.ANY,
): String {
    fun shown(alias: String) = view.shown(alias) + subject.shown(alias)
    if (scope != Scope.ALL || !view.once) return "${shown("a")} ${within(scope)}"
    // Shown once: a personal asset steps back while the same is shown of the shared library.
    return """
        ${shown("a")} AND (?1 IS NULL OR a.library_id = ?1 OR NOT EXISTS (
            SELECT 1 FROM resources p JOIN resources r ON r.sha256 = p.sha256 JOIN assets s ON s.key = r.asset_key
            WHERE p.id = a.primary_resource_id AND s.library_id = ?1 AND ${shown("s")}))
        """
}

/** What [TimelineRows] reads of an asset `a` that stands for so many [photos]; `?1` is the shared library. */
internal fun timelineColumns(photos: String = "1"): String =
    """
    a.key, a.taken_at, a.width, a.height,
    a.is_video * ${Timeline.VIDEO} + a.favourite * ${Timeline.FAVOURITE}
        + (a.library_id IS ?1) * ${Timeline.SHARED} + a.archived * ${Timeline.ARCHIVED}
        + (a.contributor_id IS NOT ($OWNER)) * ${Timeline.FOREIGN} + a.live * ${Timeline.LIVE}
        + a.raw * ${Timeline.RAW},
    ifnull(a.duration_ms, -1), a.thumbhash, ifnull(a.place_id, -1), $photos
    """

/** How many columns [timelineColumns] has. */
internal const val TIMELINE_COLUMNS = 9

/** How many photos the row of [selectStacked] stands for. */
internal const val STACKED_PHOTOS = "ifnull(m.photos, 1)"

/** What tells the [Expiry] of an asset `a`: when it was trashed, on this phone too, and by whom else. */
private const val TRASHED_COLUMNS =
    """
    a.trashed_at,
    (SELECT max(c.made_at) FROM change_assets i JOIN changes c ON c.id = i.change_id
     WHERE i.asset_id = a.id AND c.field = 'trashed'),
    (SELECT u.name FROM users u WHERE u.id = a.trashed_by AND a.trashed_by IS NOT ($OWNER))
    """

/**
 * The timeline of a [view] about the [subject] and only [among] the assets with these ids unless those are null. Files
 * that are only on the phone will be the user's own, so the library shows them unless it is asked for what is shared.
 * It is narrowed to what [matches] a condition for an asset or such a file by its alias; a stack does if one of its
 * photos does, and is shown as that one.
 */
internal fun readTimeline(
    connection: SQLiteConnection,
    view: TimelineView,
    scope: Scope = Scope.ALL,
    subject: Subject = Subject.ANY,
    among: List<String>? = null,
    matches: (alias: String) -> String = { "TRUE" },
): Timeline {
    val album = view as? TimelineView.Album
    val collection = subject.collection
    val placedBy = collection?.placedBy ?: PlacedBy.TAKEN
    if (album?.order == AlbumOrder.ADDED) return readAdded(connection, album.id)
    val isOldestFirst = album?.order == AlbumOrder.OLDEST
    val order = if (isOldestFirst) "ASC" else "DESC"
    val shows = shownIn(view, scope, subject)
    val isTrash = view == TimelineView.TRASH
    val withEntries = album != null && isBeyondSync(connection, album.id)
    val selected =
        when {
            view.once -> {
                val placed = collection?.placed?.takeIf { placedBy != PlacedBy.TAKEN }
                val columns = listOfNotNull(timelineColumns(STACKED_PHOTOS), placed).joinToString()
                selectStacked(columns, shows, prefers = matches("a"))
            }

            withEntries -> {
                """
                SELECT ${timelineColumns()}, $ENTRY_COLUMNS FROM assets a JOIN online_albums l ON l.id = ?2
                LEFT JOIN online_entries o ON o.album_id = l.id AND o.asset_id = a.id WHERE $shows
                """
            }

            else -> {
                "SELECT ${timelineColumns()} ${if (isTrash) ", $TRASHED_COLUMNS" else ""} FROM assets a WHERE $shows"
            }
        }
    // The subject once more, by which SQLite finds the few photos of a person instead of asking every photo.
    val sql =
        """
        $selected ${subject.shown("a")} AND ${matches("a")} AND (?4 IS NULL OR a.id IN (SELECT value FROM json_each(?4)))
        ORDER BY ${if (placedBy == PlacedBy.TAKEN) "a.taken_at" else "${TIMELINE_COLUMNS + 1}"} $order, a.id $order
        """
    val withPhone = view == TimelineView.LIBRARY && scope != Scope.SHARED && subject == Subject.ANY && among == null
    val capacity =
        connection
            .prepare(
                """
                SELECT (${subject.atMost}) + (SELECT count(*) FROM phone_files WHERE ?1)
                    + (SELECT count(*) FROM online_entries WHERE album_id = ?2)
                """,
            ).use {
                subject.bindMost(it.bind(withPhone, album?.id))
                it.step()
                it.getLong(0).toInt()
            }
    val rows = TimelineRows(capacity, placedBy)
    val expiries = if (isTrash) ArrayList<Expiry>() else null
    val entries = if (withEntries) ArrayList<AlbumEntry>() else null
    val kept = if (isTrash) trashDays(connection)?.times(DAY) else null
    connection.prepare(sql).use { asset ->
        asset.bind(sharedLibrary(connection), album?.id, null, among?.let(::jsonOf))
        subject.bindTo(asset, connection)
        if (withPhone) {
            connection.prepare(phoneTimeline(matches("f"))).use { rows.addByTime(asset, it) }
        } else if (entries != null) {
            val seen = "SELECT $SEEN_COLUMNS FROM online_entries o WHERE ${seenThrough("?1")}"
            connection.prepare("$seen ORDER BY o.taken_at $order, o.asset_id $order").use { shared ->
                shared.bind(album?.id)
                rows.addByTime(asset, shared, isOldestFirst) { entries += entryOf(it, TIMELINE_COLUMNS) }
            }
        } else {
            while (asset.step()) {
                rows.add(asset)
                expiries?.add(expiryOf(asset, kept))
            }
        }
    }
    val cities = cityNames(connection, "SELECT DISTINCT place_id, city FROM assets WHERE place_id IS NOT NULL")
    return rows.timeline(cities, isOldestFirst, expiries, entries)
}

/**
 * The [album] by when things came into it, the last one first. Of what the sync does not bring only the server knows
 * when that was, which says no more than the order.
 */
private fun readAdded(
    connection: SQLiteConnection,
    album: String,
): Timeline {
    val capacity =
        connection
            .query(
                """
                SELECT (SELECT count(*) FROM (${entryIds("?1")}))
                    + (SELECT count(*) FROM online_entries WHERE album_id = ?1)
                """,
                album,
            ) { it.getLong(0).toInt() }
            .single()
    val rows = TimelineRows(capacity)
    val entries = ArrayList<AlbumEntry>().takeIf { isBeyondSync(connection, album) }
    // What is on its way into the album has no place in the order of the server yet, and came last.
    connection
        .prepare(
            """
            SELECT ${timelineColumns()}, $ENTRY_COLUMNS, ifnull(o.added_place, -e.added_at) AS place, a.taken_at, a.id
            FROM (${entries("?2")}) e JOIN assets a ON a.id = e.asset_id LEFT JOIN online_albums l ON l.id = ?2
                LEFT JOIN online_entries o ON o.album_id = ?2 AND o.asset_id = a.id
            WHERE a.trashed = 0
            UNION ALL
            SELECT $SEEN_COLUMNS, ifnull(o.added_place, 0), o.taken_at, o.asset_id FROM online_entries o
            WHERE ${seenThrough("?2")}
            ORDER BY place, 14 DESC, 15 DESC
            """,
        ).use {
            it.bind(sharedLibrary(connection), album)
            while (it.step()) {
                rows.add(it)
                entries?.add(entryOf(it, TIMELINE_COLUMNS))
            }
        }
    return rows.ranked(entries)
}

/** For how many days the server keeps what is in the trash; null before it has told. */
private fun trashDays(connection: SQLiteConnection): Long? =
    connection.query("SELECT trash_days FROM sync_state") { it.longOrNull(0) }.single()

/** Reads the [TRASHED_COLUMNS] of a [row], of which the trash is [kept] for so many milliseconds. */
private fun expiryOf(
    row: SQLiteStatement,
    kept: Long?,
): Expiry {
    val told = row.longOrNull(TIMELINE_COLUMNS)
    val queued = row.longOrNull(TIMELINE_COLUMNS + 1)
    // Put there on this phone, perhaps after someone else did and it was restored.
    val isQueued = queued != null && (told == null || queued > told)
    val since = if (isQueued) queued else told
    return Expiry(
        at = if (since != null && kept != null) since + kept else null,
        by = if (isQueued) null else row.textOrNull(TIMELINE_COLUMNS + 2),
    )
}

/** Gathers the rows of a timeline, in order of time, and the months they fall into by what they are [placedBy]. */
internal class TimelineRows(
    capacity: Int,
    private val placedBy: PlacedBy = PlacedBy.TAKEN,
) {
    private val keys = LongArray(capacity)
    private val takenAt = LongArray(capacity)
    private val placedAt = if (placedBy == PlacedBy.TAKEN) null else LongArray(capacity)
    private val ratios = FloatArray(capacity)
    private val flags = ByteArray(capacity)
    private val durations = IntArray(capacity)
    private var thumbhashes = ByteArray(capacity * 25)
    private val thumbhashEnds = IntArray(capacity)
    private val photos = IntArray(capacity)
    private var size = 0

    private class Gathered(
        val month: YearMonth,
        val first: Int,
        val places: HashMap<Long, Int>,
    )

    private val months = ArrayList<Gathered>()
    private var lastMonth = LongRange.EMPTY

    /**
     * Adds what [first] and [second] bring, both in the same order of time and with [timelineColumns], in one, and tells
     * [added] of each.
     */
    fun addByTime(
        first: SQLiteStatement,
        second: SQLiteStatement,
        oldestFirst: Boolean = false,
        added: (SQLiteStatement) -> Unit = {},
    ) {
        fun isNext() = first.getLong(1).compareTo(second.getLong(1)).let { if (oldestFirst) it <= 0 else it >= 0 }
        var hasFirst = first.step()
        var hasSecond = second.step()
        while (hasFirst || hasSecond) {
            val takesFirst = hasFirst && (!hasSecond || isNext())
            val row = if (takesFirst) first else second
            add(row)
            added(row)
            if (takesFirst) hasFirst = first.step() else hasSecond = second.step()
        }
    }

    /** Adds a row that begins with [timelineColumns], after which comes when it was placed unless that is when it was taken. */
    fun add(row: SQLiteStatement) {
        val width = row.longOrNull(2) ?: 0
        val height = row.longOrNull(3) ?: 0
        add(
            key = row.getLong(0),
            takenAt = row.getLong(1),
            placedAt = row.getLong(if (placedAt == null) 1 else TIMELINE_COLUMNS),
            ratio = if (width > 0 && height > 0) width.toFloat() / height else 1f,
            flags = row.getLong(4).toInt(),
            durationMs = row.getLong(5).coerceAtMost(Int.MAX_VALUE.toLong()).toInt(),
            thumbhash = if (row.isNull(6)) null else row.getBlob(6),
            place = row.getLong(7),
            photos = row.getLong(8).toInt(),
        )
    }

    fun add(
        key: Long,
        takenAt: Long,
        placedAt: Long,
        ratio: Float,
        flags: Int,
        durationMs: Int,
        thumbhash: ByteArray?,
        place: Long,
        photos: Int,
    ) {
        if (placedAt !in lastMonth) {
            val month = YearMonth.from(Instant.ofEpochMilli(placedAt).atOffset(ZoneOffset.UTC))
            lastMonth = startOf(month) until startOf(month.plusMonths(1))
            months += Gathered(month, size, HashMap())
        }
        if (place >= 0) months.last().places.merge(place, 1, Int::plus)
        keys[size] = key
        this.takenAt[size] = takenAt
        this.placedAt?.set(size, placedAt)
        ratios[size] = ratio
        this.flags[size] = flags.toByte()
        durations[size] = durationMs
        this.photos[size] = photos
        val start = if (size == 0) 0 else thumbhashEnds[size - 1]
        val end = start + (thumbhash?.size ?: 0)
        if (end > thumbhashes.size) thumbhashes = thumbhashes.copyOf(maxOf(end, thumbhashes.size * 2))
        thumbhash?.copyInto(thumbhashes, start)
        thumbhashEnds[size] = end
        size += 1
    }

    private fun startOf(month: YearMonth) =
        month
            .atDay(1)
            .atStartOfDay()
            .toInstant(ZoneOffset.UTC)
            .toEpochMilli()

    fun timeline(
        cities: Map<Long, CityName>,
        oldestFirst: Boolean,
        expiries: List<Expiry?>? = null,
        entries: List<AlbumEntry>? = null,
    ) = packed(
        months.mapIndexed { index, month -> finished(month, months.getOrNull(index + 1)?.first ?: size, cities) },
        oldestFirst = oldestFirst,
        expiries = expiries,
        entries = entries,
    )

    fun ranked(ranks: IntArray) = packed(emptyList(), ranks = ranks)

    /** In the order they were added in here. */
    fun ranked(entries: List<AlbumEntry>?) = packed(emptyList(), ranks = IntArray(size) { it }, entries = entries)

    private fun packed(
        months: List<Month>,
        oldestFirst: Boolean = false,
        ranks: IntArray? = null,
        expiries: List<Expiry?>? = null,
        entries: List<AlbumEntry>? = null,
    ) = Timeline(
        keys.copyOf(size),
        takenAt.copyOf(size),
        ratios.copyOf(size),
        flags.copyOf(size),
        durations.copyOf(size),
        thumbhashes.copyOf(if (size == 0) 0 else thumbhashEnds[size - 1]),
        thumbhashEnds.copyOf(size),
        photos.copyOf(size),
        months,
        oldestFirst,
        ranks,
        expiries,
        entries,
        placedBy,
        placedAt?.copyOf(size),
    )

    private fun finished(
        month: Gathered,
        end: Int,
        cities: Map<Long, CityName>,
    ): Month {
        // Places of one name, such as the parts of a region, count as one.
        val counts = HashMap<CityName, Int>()
        month.places.forEach { (place, count) -> cities[place]?.let { counts.merge(it, count, Int::plus) } }
        val named =
            counts.entries
                .sortedWith(compareByDescending<Map.Entry<CityName, Int>> { it.value }.thenBy { it.key.city })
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
