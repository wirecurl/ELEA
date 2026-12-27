package elea.store

import androidx.sqlite.SQLiteConnection

/** The photos of a stack that a view shows, the earliest first. */
public class Stack(
    public val photos: Timeline,
    /** The key photo, unless the view leaves it out. */
    public val keyPhoto: Long?,
    /** The photo asked for or, if the view leaves that out, the one after it or, after the last, the one before. */
    public val current: Long,
)

/**
 * The key photos picked on this phone that the server does not know of yet, as `stack_id` and `asset_id`. CROSS JOIN
 * begins with the few changes; left to choose, SQLite begins with every stack.
 */
internal const val PICKED_KEYS =
    """
    SELECT k.stack_id, k.id AS asset_id, max(c.id) AS change_id
    FROM changes c CROSS JOIN change_assets i ON i.change_id = c.id CROSS JOIN assets k ON k.id = i.asset_id
    WHERE c.field = 'stack_key' AND k.stack_id IS NOT NULL GROUP BY k.stack_id
    """

/** The order within a stack: by capture time, those without one last. */
internal const val STACK_ORDER = "a.capture_source IS NULL, iif(a.capture_source IS NULL, 0, a.taken_at), a.id"

/**
 * Selects [columns] of what a view [shows], a condition for an asset `a`, with a stack as one: as its key photo or, if
 * the view leaves that out, as the earliest it shows. `m.photos` counts them, null for an asset on its own. Only the
 * [stacks] with this condition need to be looked at. A stack never spans two libraries, so when a move that waits for
 * the server takes some of it to the other one, each library has a stack of its own. Of the photos of a stack those that
 * the condition [prefers] come first.
 */
internal fun selectStacked(
    columns: String,
    shows: String,
    stacks: String = "a.stack_id IS NOT NULL",
    prefers: String = "TRUE",
): String =
    """
    WITH picked AS MATERIALIZED ($PICKED_KEYS), stacked AS MATERIALIZED (
        SELECT a.key, count(*) OVER stack AS photos, row_number() OVER stack AS place
        FROM assets a LEFT JOIN stacks s ON s.id = a.stack_id LEFT JOIN picked p ON p.stack_id = a.stack_id
        WHERE $stacks AND $shows
        WINDOW stack AS (
            PARTITION BY a.stack_id, a.library_id
            ORDER BY ($prefers) DESC, a.id IS NOT coalesce(p.asset_id, s.key_asset_id), $STACK_ORDER
            ROWS BETWEEN UNBOUNDED PRECEDING AND UNBOUNDED FOLLOWING)
    )
    SELECT $columns FROM assets a LEFT JOIN stacked m ON m.key = a.key
    WHERE (m.place = 1 OR a.stack_id IS NULL AND $shows)
    """

/**
 * The stack of the asset with this [key] as [view] shows it of [scope] and the [subject]; null when it is in none, all of
 * it is left out, or the view shows every photo on its own.
 */
internal fun readStack(
    connection: SQLiteConnection,
    key: Long,
    view: TimelineView,
    scope: Scope,
    subject: Subject,
): Stack? {
    if (!view.once) return null

    class Member(
        val key: Long,
        val library: String,
        val isShown: Boolean,
        val isKeyPhoto: Boolean,
    )
    val shared = sharedLibrary(connection)
    val shows = shownIn(view, scope, subject)
    val sql =
        """
        SELECT a.key, a.library_id, $shows, a.id IS coalesce(
            (SELECT asset_id FROM ($PICKED_KEYS) WHERE stack_id = a.stack_id),
            (SELECT key_asset_id FROM stacks WHERE stacks.id = a.stack_id))
        FROM assets a WHERE a.stack_id = (SELECT stack_id FROM assets WHERE key = ?4) ORDER BY $STACK_ORDER
        """
    val members =
        connection.prepare(sql).use { member ->
            subject.bindTo(member.bind(shared, null, null, key), connection)
            member.rows { Member(it.getLong(0), it.getText(1), it.getLong(2) == 1L, it.getLong(3) == 1L) }
        }
    val at = members.indexOfFirst { it.key == key }
    if (at < 0) return null
    val current =
        members.drop(at).firstOrNull { it.isShown } ?: members.take(at).lastOrNull { it.isShown } ?: return null
    val shown = members.filter { it.isShown && it.library == current.library }
    val rows = TimelineRows(shown.size)
    connection.prepare("SELECT ${timelineColumns()} FROM assets a WHERE a.key = ?2").use { row ->
        shown.forEach {
            row.reset()
            if (row.bind(shared, it.key).step()) rows.add(row)
        }
    }
    return Stack(rows.timeline(emptyMap(), oldestFirst = true), shown.firstOrNull { it.isKeyPhoto }?.key, current.key)
}

/** What [view] shows of the assets with these [keys], each together with all of its stack, the newest first. */
internal fun readWithStacks(
    connection: SQLiteConnection,
    keys: LongArray,
    view: TimelineView,
    scope: Scope,
    subject: Subject,
): Timeline {
    val stacks =
        """
        SELECT m.key FROM assets r JOIN assets m ON m.stack_id = r.stack_id AND m.library_id = r.library_id
        WHERE r.key IN (SELECT value FROM json_each(?))
        """
    val stacked = if (view.once) connection.query(stacks, jsonOf(keys.asList())) { it.getLong(0) } else emptyList()
    val all = keys.toSet() + stacked
    val sql =
        """
        SELECT ${timelineColumns()} FROM assets a
        WHERE a.key IN (SELECT value FROM json_each(?4)) AND ${shownIn(view, scope, subject)}
        ORDER BY a.taken_at DESC, a.id DESC
        """
    return connection.prepare(sql).use { row ->
        row.bind(sharedLibrary(connection), (view as? TimelineView.Album)?.id, null, jsonOf(all))
        subject.bindTo(row, connection)
        val rows = TimelineRows(all.size)
        while (row.step()) rows.add(row)
        rows.timeline(emptyMap(), oldestFirst = false)
    }
}
