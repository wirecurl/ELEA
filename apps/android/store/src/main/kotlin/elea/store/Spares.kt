package elea.store

import androidx.sqlite.SQLiteConnection
import elea.media.MediaItem
import elea.media.MediaKind
import kotlinx.serialization.Serializable

/** What stays on the phone whenever space is freed up. */
@Serializable
public data class SpaceRules(
    /** What was taken in so many last days stays; null for nothing. */
    val keepDays: Int? = 30,
    /** What the phone's own gallery marks as a favourite stays. */
    val keepFavourites: Boolean = true,
)

/** So many photos and videos, which may be made of more [files], and the space they take. */
@Serializable
public data class Amount(
    val photos: Int = 0,
    val videos: Int = 0,
    val files: Int = 0,
    val bytes: Long = 0,
) {
    internal operator fun plus(other: Amount) =
        Amount(photos + other.photos, videos + other.videos, files + other.files, bytes + other.bytes)
}

/** A file of the phone as it was when its content was read. */
internal data class SpareFile(
    val item: MediaItem,
    val sha256: String,
)

/**
 * A photo or video the server has as well, with all of the phone's files that belong to it: its RAW, its clip and every
 * copy. They go together or not at all.
 */
public class Spare internal constructor(
    /** Of its entry in the timeline, which stays. */
    public val key: Long,
    private val isVideo: Boolean,
    internal val files: List<SpareFile>,
) {
    public val amount: Amount =
        Amount(
            photos = if (isVideo) 0 else 1,
            videos = if (isVideo) 1 else 0,
            files = files.size,
            bytes = files.sumOf { it.item.size },
        )
}

/** What the phone can spare, the newest first. */
public class Spares internal constructor(
    public val all: List<Spare>,
    /** The same as entries to look through. */
    public val timeline: Timeline,
)

/** All of [amounts] together. */
public fun total(amounts: Iterable<Spare>): Amount = amounts.fold(Amount()) { sum, spare -> sum + spare.amount }

/** What the files of one shot have in common, be they side by side as a camera writes them. */
internal data class Shot(
    val volume: String,
    val folder: String,
    val name: String,
)

internal val MediaItem.shot: Shot
    get() = Shot(key.volume, folder, name.substringBeforeLast('.').replace(NAME_ENDINGS, "").lowercase())

/** A Pixel says in the name what each file of a shot is: `PXL_1.RAW-01.COVER.jpg` and `PXL_1.RAW-02.ORIGINAL.dng`. */
private val NAME_ENDINGS = Regex("""(\.[A-Z][A-Z0-9_-]*)+$""")

/**
 * The shots of which the server has every file and [mayGo] lets every file go, by the file and the wall clock when it
 * was taken. That the server has them is what the store knows, which proves nothing yet.
 */
internal fun readSpares(
    connection: SQLiteConnection,
    mayGo: (MediaItem, takenAt: Long) -> Boolean,
): Spares {
    class Row(
        val item: MediaItem,
        val sha256: ByteArray?,
        val asset: Long?,
        val takenAt: Long,
        val isCompanion: Boolean,
        val isSafe: Boolean,
    )
    val rows =
        connection.query(
            """
            $PHONE_ITEM, f.sha256, f.asset_key, f.taken_at, f.companion, ifnull(a.trashed + a.server_trashed, 1) = 0
            FROM phone_files f JOIN phone_volumes v ON v.name = f.volume AND v.mounted = 1
                LEFT JOIN assets a ON a.key = f.asset_key
            ORDER BY f.taken_at DESC, f.key DESC
            """,
        ) { row ->
            Row(
                item = phoneItem(row),
                sha256 = if (row.isNull(PHONE_ITEM_COLUMNS)) null else row.getBlob(PHONE_ITEM_COLUMNS),
                asset = row.longOrNull(PHONE_ITEM_COLUMNS + 1),
                takenAt = row.getLong(PHONE_ITEM_COLUMNS + 2),
                isCompanion = row.getLong(PHONE_ITEM_COLUMNS + 3) == 1L,
                isSafe = row.getLong(PHONE_ITEM_COLUMNS + 4) == 1L,
            )
        }
    val spares =
        rows.together { listOfNotNull(it.item.shot, it.asset) }.mapNotNull { shot ->
            val shown = shot.minWith(compareBy({ it.isCompanion }, { it.item.kind }))
            val key = shown.asset
            if (key == null || !shot.all { it.isSafe && mayGo(it.item, it.takenAt) }) return@mapNotNull null
            Spare(
                key,
                isVideo = shown.item.kind == MediaKind.VIDEO,
                files = shot.map { SpareFile(it.item, it.sha256?.toHexString() ?: return@mapNotNull null) },
            )
        }
    return Spares(spares, readEntries(connection, spares.map { it.key }))
}

/** Parts a list into those that have any of their [marks] in common, be it by way of others. */
internal fun <T> List<T>.together(marks: (T) -> List<Any>): List<List<T>> {
    val leaders = IntArray(size) { it }

    fun leader(of: Int): Int {
        var at = of
        while (leaders[at] != at) at = leaders[at]
        leaders[of] = at
        return at
    }
    val first = HashMap<Any, Int>()
    forEachIndexed { index, each ->
        marks(each).forEach { mark ->
            val other = first.putIfAbsent(mark, index)
            if (other != null) leaders[leader(index)] = leader(other)
        }
    }
    return indices.groupBy(::leader).values.map { it.map(::get) }
}

/** The assets with these [keys] as entries, the newest first, wherever the timeline has them. */
private fun readEntries(
    connection: SQLiteConnection,
    keys: List<Long>,
): Timeline {
    val sql =
        """
        SELECT ${timelineColumns()} FROM assets a WHERE a.key IN (SELECT value FROM json_each(?2))
        ORDER BY a.taken_at DESC, a.id DESC
        """
    return connection.prepare(sql).use { row ->
        row.bind(sharedLibrary(connection), jsonOf(keys))
        val rows = TimelineRows(keys.size)
        while (row.step()) rows.add(row)
        rows.timeline(emptyMap(), oldestFirst = false)
    }
}
