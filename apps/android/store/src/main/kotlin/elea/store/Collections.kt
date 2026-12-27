package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement

/**
 * Photos and videos that belong together by what is known of them, in the order they are listed. Nobody fills one: it
 * always holds what fits now, by the same rules as on the server.
 */
public enum class PhotoCollection(
    /** As the server calls it. */
    public val key: String,
) {
    /** What arrived in the last 30 days, by when it did. */
    RECENTLY_ADDED("recentlyAdded") {
        override val placedBy get() = PlacedBy.ADDED
        override val placed get() = "a.created_at"

        override fun shown(alias: String) = "$alias.created_at >= $RECENT"
    },

    /** The photos with an edit that the user made in the last 30 days, by when they last did. */
    RECENTLY_EDITED("recentlyEdited") {
        override val placedBy get() = PlacedBy.EDITED
        override val placed get() = "(SELECT e.made_at FROM ($OWN_EDITS) e WHERE e.asset_id = a.id)"

        override fun shown(alias: String) = "$alias.id IN (SELECT asset_id FROM ($OWN_EDITS) WHERE made_at >= $RECENT)"
    },

    /** What the user took with a camera themselves: neither what a guest sent nor what they took over from others. */
    TAKEN_BY_ME("takenByMe") {
        override fun shown(alias: String) =
            "${has(alias, Trait.TAKEN_BY_CONTRIBUTOR)} AND $alias.contributor_id = ($OWNER)"
    },
    VIDEOS("videos") {
        override fun shown(alias: String) = "$alias.is_video = 1"
    },
    LIVE_PHOTOS("livePhotos") {
        override fun shown(alias: String) = "$alias.live = 1"
    },
    SELFIES("selfies") {
        override fun shown(alias: String) = has(alias, Trait.SELFIE)
    },
    PANORAMAS("panoramas") {
        override fun shown(alias: String) = has(alias, Trait.PANORAMA)
    },

    /** Photos taken in a burst, which show as stacks. */
    BURSTS("bursts") {
        override fun shown(alias: String) = "$alias.stack_id IN (SELECT id FROM stacks WHERE kind = 'burst')"
    },
    SCREENSHOTS("screenshots") {
        override fun shown(alias: String) = has(alias, Trait.SCREENSHOT)
    },
    RAW("raw") {
        override fun shown(alias: String) = "$alias.raw = 1"
    },
    DOCUMENTS("documents") {
        override val content get() = PhotoContent.DOCUMENT

        override fun shown(alias: String) = has(alias, Trait.DOCUMENT)
    },
    RECEIPTS("receipts") {
        override val content get() = PhotoContent.RECEIPT

        override fun shown(alias: String) = has(alias, Trait.RECEIPT)
    },
    HANDWRITING("handwriting") {
        override val content get() = PhotoContent.HANDWRITING

        override fun shown(alias: String) = has(alias, Trait.HANDWRITING)
    },
    ILLUSTRATIONS("illustrations") {
        override val content get() = PhotoContent.ILLUSTRATION

        override fun shown(alias: String) = has(alias, Trait.ILLUSTRATION)
    },
    QR_CODES("qrCodes") {
        override fun shown(alias: String) = has(alias, Trait.QR_CODE)
    },
    ;

    /** What its photos show, where a user can say that one does not; null for any other. */
    public open val content: PhotoContent? get() = null

    /** Whether the server finds what belongs here by looking at the photos, of which it may not have seen all. */
    public val isRecognised: Boolean get() = content != null || this == QR_CODES

    public open val placedBy: PlacedBy get() = PlacedBy.TAKEN

    /** When an asset `a` is placed in its timeline, in SQL. */
    internal open val placed: String get() = "a.taken_at"

    /** The condition for an asset, by its [alias] in SQL. */
    internal abstract fun shown(alias: String): String
}

/** What an asset is besides its kind, as bits of `traits` in the store. */
internal object Trait {
    /** Its contributor took it with a camera. */
    const val TAKEN_BY_CONTRIBUTOR = 1
    const val SELFIE = 2
    const val PANORAMA = 4
    const val SCREENSHOT = 8
    const val DOCUMENT = 16
    const val RECEIPT = 32
    const val HANDWRITING = 64
    const val ILLUSTRATION = 128
    const val QR_CODE = 256
}

internal fun has(
    alias: String,
    trait: Int,
) = "$alias.traits & $trait <> 0"

/** From when on something counts as recent: midnight in UTC, so a list and its cover agree throughout the day. */
private const val RECENT = "unixepoch('now', 'start of day', '-30 days') * 1000"

/**
 * When the user last edited each photo that shows an edit, as `asset_id` and `made_at`. A queued edit counts from when it
 * was made; to go back to the file or to an earlier edit is not to edit. Beside max(), SQLite takes the other columns from
 * the row that has it.
 */
private const val OWN_EDITS =
    """
    SELECT asset_id, own_edit_at AS made_at FROM edits
    WHERE own_edit_at IS NOT NULL AND asset_id NOT IN (SELECT asset_id FROM change_edits)
    UNION ALL
    SELECT q.asset_id, CASE WHEN q.settings IS NULL THEN NULL WHEN q.field = 'photo_undo' THEN e.own_edit_at
        ELSE q.made_at END
    FROM (
        SELECT i.asset_id, i.settings, c.field, c.made_at, max(i.change_id)
        FROM change_edits i JOIN changes c ON c.id = i.change_id GROUP BY i.asset_id
    ) q LEFT JOIN edits e ON e.asset_id = q.asset_id
    """

/** A collection that holds something. */
public data class CollectionSummary(
    val collection: PhotoCollection,
    /** A stack counts once. */
    val count: Int,
    /** The first its timeline shows. */
    val cover: Cover,
)

/** What the phone can say of the collections. */
public data class Collections(
    /** Those that hold something; null while there are photos of which nobody has said yet where they belong. */
    val all: List<CollectionSummary>?,
    /** Whether everything the server has arrived; until then more may come. */
    val complete: Boolean,
    /** Whether the server can say where photos belong; null before it was asked. */
    val isTold: Boolean?,
)

/** The condition for a store that knows of each of its photos where it belongs. */
private const val KNOWS_ALL = "NOT EXISTS (SELECT 1 FROM assets WHERE traits IS NULL)"

/** Whether the store knows of each of its photos where it belongs. */
internal fun knowsCollections(connection: SQLiteConnection): Boolean =
    connection.query("SELECT $KNOWS_ALL") { it.getLong(0) }.single() == 1L

/** Whether everything the server has is here, which it is not either while all of it arrives anew. */
internal fun hasEverything(connection: SQLiteConnection): Boolean =
    connection.query("SELECT complete AND NOT resyncing FROM sync_state") { it.getLong(0) }.single() == 1L

internal fun readCollections(
    connection: SQLiteConnection,
    scope: Scope,
): Collections {
    val all = if (knowsCollections(connection)) Gathering(connection, scope).read() else null
    val isTold =
        connection.query("SELECT tells_collections FROM sync_state") { it.longOrNull(0)?.let { told -> told == 1L } }
    return Collections(all, hasEverything(connection), isTold.single())
}

/** The first asset of a collection, in the order of its timeline. */
private class First(
    val placed: Long,
    val id: String,
    val cover: Cover,
) : Comparable<First> {
    override fun compareTo(other: First) = compareValuesBy(this, other, First::placed, First::id)
}

/**
 * Counts what the library shows of [scope] by collection and finds the first of each, as the timelines of them have it.
 * To read those one by one takes several times as long: nearly all photos are neither in a stack nor in both libraries,
 * so SQLite counts them in one go, and only the others are looked at one by one.
 */
private class Gathering(
    private val connection: SQLiteConnection,
    private val scope: Scope,
) {
    private val shared = sharedLibrary(connection)
    private val library = "${TimelineView.LIBRARY.shown("a")} ${within(scope)}"
    private val counts = IntArray(PhotoCollection.entries.size)
    private val firsts = arrayOfNulls<First>(PhotoCollection.entries.size)

    /**
     * The personal assets the shared library shows as well, as `key`, with the `twin` there. Few files are there twice, so
     * this begins with them.
     */
    private val twins =
        """
        SELECT a.key, s.key AS twin
        FROM (SELECT sha256 FROM resources GROUP BY sha256 HAVING count(*) > 1) d
            CROSS JOIN resources p ON p.sha256 = d.sha256
            CROSS JOIN assets a ON a.key = p.asset_key AND a.primary_resource_id = p.id
            CROSS JOIN resources r ON r.sha256 = d.sha256 CROSS JOIN assets s ON s.key = r.asset_key
        WHERE ${scope == Scope.ALL} AND a.library_id <> ?1 AND s.library_id = ?1 AND ${TimelineView.LIBRARY.shown("s")}
        """

    fun read(): List<CollectionSummary> {
        countSingle()
        countOthers()
        return PhotoCollection.entries.mapNotNull { collection ->
            firsts[collection.ordinal]?.let { CollectionSummary(collection, counts[collection.ordinal], it.cover) }
        }
    }

    /** Counts what is neither in a stack nor in both libraries. */
    private fun countSingle() {
        val columns =
            PhotoCollection.entries.joinToString {
                val placed = "iif(${it.shown("a")}, ${it.placed}, NULL)"
                "count($placed), max($placed)"
            }
        val sql =
            """
            WITH twins AS MATERIALIZED ($twins) SELECT $columns FROM assets a
            WHERE $library AND a.stack_id IS NULL AND a.key NOT IN (SELECT key FROM twins)
            """
        connection.prepare(sql).use { row ->
            row.bind(shared).step()
            PhotoCollection.entries.forEach { collection ->
                val at = collection.ordinal
                counts[at] = row.getLong(at * 2).toInt()
                firsts[at] = row.longOrNull(at * 2 + 1)?.let { firstAt(collection, it) }
            }
        }
    }

    /** The first of those outside a stack that are placed at one time. */
    private fun firstAt(
        collection: PhotoCollection,
        placed: Long,
    ): First =
        connection
            .query(
                """
                SELECT $COVER_COLUMNS FROM assets a
                WHERE ${shownIn(TimelineView.LIBRARY, scope, Subject(collection = collection))}
                    AND a.stack_id IS NULL AND ${collection.placed} = ?2
                ORDER BY a.id DESC LIMIT 1
                """,
                shared,
                placed,
            ) { firstOf(it, placed) }
            .single()

    /**
     * Counts the others: a stack once, as its key photo or, if that does not belong there, the earliest that does, and a
     * personal photo unless its twin belongs there, too.
     */
    private fun countOthers() {
        val collections = PhotoCollection.entries
        val fits =
            collections.joinToString(" + ") {
                val twinFits =
                    "a.key IN (SELECT t.key FROM twins t JOIN assets s ON s.key = t.twin WHERE ${it.shown("s")})"
                "ifnull((${it.shown("a")} AND NOT $twinFits) << ${it.ordinal}, 0)"
            }
        val sql =
            """
            WITH picked AS MATERIALIZED ($PICKED_KEYS), twins AS MATERIALIZED ($twins)
            SELECT $COVER_COLUMNS, a.stack_id, a.library_id, $fits, ${collections.joinToString { it.placed }}
            FROM assets a LEFT JOIN stacks k ON k.id = a.stack_id LEFT JOIN picked p ON p.stack_id = a.stack_id
            WHERE $library AND (a.stack_id IS NOT NULL OR a.key IN (SELECT key FROM twins))
            ORDER BY a.stack_id, a.library_id, a.id IS NOT coalesce(p.asset_id, k.key_asset_id), $STACK_ORDER
            """
        connection.prepare(sql).use { row ->
            row.bind(shared)
            var stack: Pair<String, String>? = null
            var counted = 0
            while (row.step()) {
                val of = row.textOrNull(3)?.let { it to row.getText(4) }
                if (of == null || of != stack) counted = 0
                stack = of
                val news = row.getLong(5).toInt() and counted.inv()
                counted = counted or news
                collections.forEach { collection ->
                    val at = collection.ordinal
                    if (news and (1 shl at) != 0) {
                        counts[at] += 1
                        val placed = row.getLong(6 + at)
                        val first = firsts[at]
                        if (first == null || placed >= first.placed) {
                            firsts[at] = firstOf(row, placed).let { if (first == null) it else maxOf(first, it) }
                        }
                    }
                }
            }
        }
    }

    private fun firstOf(
        row: SQLiteStatement,
        placed: Long,
    ) = First(placed, row.getText(0), Cover(row.getLong(1), if (row.isNull(2)) null else row.getBlob(2)))
}

/** What [First] is made of. */
private const val COVER_COLUMNS = "a.id, a.key, a.thumbhash"
