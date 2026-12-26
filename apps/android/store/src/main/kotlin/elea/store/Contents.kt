package elea.store

import androidx.sqlite.SQLiteConnection

/** What a photo can be recognised to show, which whoever may change the photo can correct. */
public enum class PhotoContent(
    /** As the server calls it. */
    internal val key: String,
    internal val trait: Int,
) {
    DOCUMENT("document", Trait.DOCUMENT),
    RECEIPT("receipt", Trait.RECEIPT),
    HANDWRITING("handwriting", Trait.HANDWRITING),
    ILLUSTRATION("illustration", Trait.ILLUSTRATION),
}

internal fun contentsOf(traits: Int): Set<PhotoContent> =
    PhotoContent.entries.filterTo(HashSet()) { traits and it.trait != 0 }

/**
 * The traits an asset of the table `assets` shows: what the server said with the queued changes on top. A photo that
 * becomes a receipt is found among those and no longer among the documents, unless somebody says so, as on the server.
 */
internal val SHOWN_TRAITS: String =
    PhotoContent.entries.joinToString(
        prefix = "(server_traits & ~${PhotoContent.entries.sumOf { it.trait }})",
        separator = "",
    ) {
        val told = "server_traits & ${it.trait} <> 0"
        val left = if (it == PhotoContent.DOCUMENT) "iif(${queued(PhotoContent.RECEIPT)} = 1, 0, $told)" else told
        " | (coalesce(${queued(it)}, $left) * ${it.trait})"
    }

/** Whether the server has ever told what a photo shows. */
internal fun tellsContents(connection: SQLiteConnection): Boolean =
    connection.query("SELECT tells_contents FROM sync_state") { it.getLong(0) }.single() == 1L

private fun queued(content: PhotoContent) = queued(Field.CONTENT.text, content.key)

/** What takes back what was said of what photos show. */
public class ContentUndo internal constructor(
    internal val done: List<Said>,
) {
    /** Whether the [assets] show [content]. */
    internal class Said(
        val content: PhotoContent,
        val shows: Boolean,
        val assets: List<String>,
    )

    /** How many photos it is about. */
    public val count: Int get() = done.flatMapTo(HashSet()) { it.assets }.size
}

/**
 * Says of those of the assets with these [keys] that show [content] that they do not, and queues it for the server. Null
 * when there is none.
 */
internal fun deny(
    connection: SQLiteConnection,
    content: PhotoContent,
    keys: LongArray,
): ContentUndo? {
    val ids =
        connection.prepare("SELECT id FROM assets WHERE key = ? AND $CORRECTABLE AND traits & ? <> 0").use { find ->
            keys.distinct().mapNotNull { key ->
                find.reset()
                if (find.bind(key, content.trait).step()) find.getText(0) else null
            }
        }
    if (ids.isEmpty()) return null
    say(connection, content, shows = false, ids)
    return ContentUndo(listOf(ContentUndo.Said(content, shows = false, ids)))
}

/** Says that the photo with this [key] [shows] just these, and queues that. Null when it is so already. */
internal fun recognise(
    connection: SQLiteConnection,
    key: Long,
    shows: Set<PhotoContent>,
): ContentUndo? {
    val sql = "SELECT id, traits FROM assets WHERE key = ? AND $CORRECTABLE AND traits IS NOT NULL"
    val (id, traits) =
        connection.query(sql, key) { it.getText(0) to it.getLong(1).toInt() }.firstOrNull()
            ?: return null
    val before = contentsOf(traits)
    val news = PhotoContent.entries.filter { (it in shows) != (it in before) }
    if (news.isEmpty()) return null
    // One found to be a document, too, shows only as a receipt. It would turn into a document once it is no receipt, so it
    // is said to be neither. Undoing leaves that, as nothing showed of it.
    if (PhotoContent.RECEIPT in news && PhotoContent.RECEIPT in before && PhotoContent.DOCUMENT !in before + shows) {
        say(connection, PhotoContent.DOCUMENT, shows = false, listOf(id))
    }
    news.forEach { say(connection, it, it in shows, listOf(id)) }
    return ContentUndo(news.map { ContentUndo.Said(it, it in shows, listOf(id)) })
}

/** Takes back what was said, as far as it is so still; says whether that changed anything. */
internal fun undo(
    connection: SQLiteConnection,
    undo: ContentUndo,
): Boolean =
    undo.done
        .map { said ->
            val sql = "SELECT id FROM assets WHERE id = ? AND $CORRECTABLE AND (traits & ? <> 0) = ?"
            val ids =
                connection.prepare(sql).use { find ->
                    said.assets.filter {
                        find.reset()
                        find.bind(it, said.content.trait, said.shows).step()
                    }
                }
            say(connection, said.content, !said.shows, ids)
            ids.isNotEmpty()
        }.any { it }

/** What the server takes such a correction of. */
private const val CORRECTABLE = "is_video = 0 AND trashed = 0"

private fun say(
    connection: SQLiteConnection,
    content: PhotoContent,
    shows: Boolean,
    ids: List<String>,
) {
    ids.chunked(MAX_COMMAND_ASSETS).forEach {
        insert(connection, Field.CONTENT, shows, name = content.key, assetIds = it)
    }
    apply(connection, ids)
}
