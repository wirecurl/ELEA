package elea.store

import androidx.sqlite.SQLiteConnection
import elea.core.ApiClient
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.putJsonArray

/** What hiding entries of the library comes to, with the rest of their stacks and what has the same file. */
public data class HidingFacts(
    /** How many more the stacks take along. */
    val along: Int,
    /** How many are in the shared library, where the others go on seeing them. */
    val inSharedLibrary: Int,
    /** Those of them the user brought in, which they may move to their own library first. */
    val contributed: LongArray,
    /** How many disappear for others too, who see them through the user; null when the server could not be asked. */
    val leavingAlbums: Int?,
)

/** What was hidden, which can be taken back for a few minutes on the server. */
public class Hiding internal constructor(
    internal val done: List<Done>,
    /** The files that show it in the phone's gallery. */
    public val copies: List<HiddenCopy>,
) {
    internal class Done(
        val command: String,
        val assets: List<String>,
    )
}

@Serializable
internal class HidingAnswer(
    val photos: List<Photo>,
) {
    @Serializable
    class Photo(
        /** Its asset and those with the same file, always in the same order. */
        val assetIds: List<String>,
        val leavesAlbums: Boolean,
    )
}

@Serializable
internal class Checked(
    val items: List<Item>,
) {
    @Serializable
    class Item(
        val found: String? = null,
    )
}

/** How many photos disappear for others too when the user hides these [assets]. */
internal suspend fun ApiClient.leavingAlbumsWith(assets: List<String>): Int {
    val leaving = HashSet<String>()
    // Two parts may both tell of a photo, which has one of its assets in each or a stack in both.
    assets.chunked(MAX_COMMAND_ASSETS).forEach { part ->
        val body = buildJsonObject { putJsonArray("assetIds") { part.forEach { add(it) } } }
        val answer: HidingAnswer = send("POST", "api/hidden/preview", body)
        answer.photos.filter { it.leavesAlbums }.mapTo(leaving) { it.assetIds.first() }
    }
    return leaving.size
}

/** The assets with these [keys] that are shown. */
internal fun shownIds(
    connection: SQLiteConnection,
    keys: LongArray,
): List<String> =
    connection.query(
        "SELECT id FROM assets WHERE trashed = 0 AND key IN (SELECT value FROM json_each(?)) ORDER BY key",
        jsonOf(keys.toList()),
    ) { it.getText(0) }

/** What it comes to for [assets] and all that goes with them, but for what only the server knows. */
internal fun readHidingFacts(
    connection: SQLiteConnection,
    assets: List<String>,
): HidingFacts {
    val all = together(connection, assets).toList()
    val files = "SELECT DISTINCT p.sha256 FROM assets a JOIN resources p ON p.id = a.primary_resource_id"
    val shared =
        connection.query(
            """
            SELECT a.key, a.contributor_id IS ($OWNER) FROM assets a JOIN libraries l ON l.id = a.library_id
            WHERE l.kind = 'shared' AND a.id IN (SELECT value FROM json_each(?))
            """,
            jsonOf(all),
        ) { it.getLong(0) to (it.getLong(1) == 1L) }
    val along =
        connection.query(
            """
            SELECT count(*) FROM ($files WHERE a.id IN (SELECT value FROM json_each(?1))
                EXCEPT $files WHERE a.id IN (SELECT value FROM json_each(?2)))
            """,
            jsonOf(all),
            jsonOf(assets),
        ) { it.getLong(0).toInt() }
    return HidingFacts(
        along = along.single(),
        inSharedLibrary = shared.size,
        contributed = shared.filter { it.second }.map { it.first }.toLongArray(),
        leavingAlbums = null,
    )
}

/**
 * The [assets] with those the server hides together with them: the rest of a stack, and what has the same file, by the
 * file an asset is made from on one of the two sides.
 */
private fun together(
    connection: SQLiteConnection,
    assets: List<String>,
): Set<String> {
    val found = LinkedHashSet(assets)
    val open = ArrayDeque(assets)
    connection
        .prepare(
            """
            SELECT o.id FROM assets a JOIN assets o ON o.stack_id = a.stack_id WHERE a.id = ?1
            UNION SELECT o.id FROM assets a JOIN resources p ON p.id = a.primary_resource_id
                JOIN resources r ON r.sha256 = p.sha256 JOIN assets o ON o.key = r.asset_key WHERE a.id = ?1
            UNION SELECT o.id FROM assets a JOIN resources r ON r.asset_key = a.key
                JOIN resources p ON p.sha256 = r.sha256
                JOIN assets o ON o.key = p.asset_key AND o.primary_resource_id = p.id WHERE a.id = ?1
            """,
        ).use { beside ->
            while (open.isNotEmpty()) {
                beside.reset()
                beside.bind(open.removeFirst())
                while (beside.step()) beside.getText(0).let { if (found.add(it)) open += it }
            }
        }
    return found
}

/** Shows none of the entries with these [keys] any more, nor what goes with them, and queues that for the server. */
internal fun hide(
    connection: SQLiteConnection,
    keys: LongArray,
): Hiding? {
    val ids = shownIds(connection, keys)
    if (ids.isEmpty()) return null
    // In commands of what goes together, so that none is refused for what another has hidden already.
    val groups = ArrayList<List<String>>()
    val left = LinkedHashSet(ids)
    while (left.isNotEmpty()) {
        val group = together(connection, listOf(left.first()))
        left -= group
        groups += group.toList()
    }
    val done = ArrayList<Hiding.Done>()
    var command = ArrayList<String>()

    fun flush() {
        if (command.isEmpty()) return
        done += Hiding.Done(insert(connection, Field.HIDDEN, value = true, assetIds = command), command)
        command = ArrayList()
    }
    groups.forEach { group ->
        if (command.size + group.size > MAX_COMMAND_ASSETS) flush()
        command += group.take(MAX_COMMAND_ASSETS)
    }
    flush()
    val assets = done.flatMap { it.assets }
    val copies = readCopies(connection, assets)
    apply(connection, assets)
    return Hiding(done, copies)
}

internal fun undo(
    connection: SQLiteConnection,
    hiding: Hiding,
) = hiding.done.forEach {
    insert(connection, Field.HIDDEN, value = false, name = it.command, assetIds = it.assets)
    apply(connection, it.assets)
}

/** Tells which pictures the phone may keep: those under the id of an asset the user does not hide, or of a file of one. */
internal class ShownIds(
    connection: SQLiteConnection,
) : AutoCloseable {
    private val find =
        connection.prepare(
            """
            SELECT 1 FROM assets WHERE id = ?1 AND trashed <> $AS_HIDDEN
            UNION ALL SELECT 1 FROM resources r JOIN assets a ON a.key = r.asset_key
                WHERE r.id = ?1 AND a.trashed <> $AS_HIDDEN
            """,
        )

    fun has(id: String): Boolean {
        find.reset()
        find.bind(id)
        return find.step()
    }

    override fun close() = find.close()
}
