package elea.store

import androidx.sqlite.SQLiteConnection
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive
import java.text.Normalizer

/** What a photo is worth to people and what it is about, as its file or a member of its library says. */
public data class PhotoLabels(
    /** One of [STARS]; null for none. */
    val stars: Int? = null,
    /** In alphabetical order. */
    val keywords: List<String> = emptyList(),
) {
    /** Whether nobody and no file gave the photo either. */
    val isEmpty: Boolean get() = stars == null && keywords.isEmpty()

    public companion object {
        public val STARS: IntRange = 1..5
    }
}

/** How many of several keywords a photo has. */
@Serializable
public enum class KeywordsMatch {
    @SerialName("all")
    ALL,

    @SerialName("any")
    ANY,
}

/** Which stars and keywords photos have. Files that are only on the phone have neither and so are never among them. */
public data class LabelFilter(
    /** At least so many, one of [PhotoLabels.STARS]; null for any. */
    val stars: Int? = null,
    /** No stars at all, which leaves [stars] null. */
    val unrated: Boolean = false,
    val keywords: List<String> = emptyList(),
    val match: KeywordsMatch = KeywordsMatch.ALL,
) {
    /** The condition for an asset, by its [alias] in SQL; `?7` is what [spellings] gives. Null for any. */
    internal fun matches(alias: String): String? =
        listOfNotNull(
            stars?.let { "$alias.rating >= $it" },
            "$alias.rating IS NULL".takeIf { unrated },
            "$alias.keywords <> '[]'".takeIf { keywords.isNotEmpty() },
            when (match) {
                KeywordsMatch.ALL -> "NOT EXISTS (SELECT 1 FROM json_each(?7) w WHERE NOT ${has(alias)})"
                KeywordsMatch.ANY -> "EXISTS (SELECT 1 FROM json_each(?7) w WHERE ${has(alias)})"
            }.takeIf { keywords.isNotEmpty() },
        ).ifEmpty { null }?.joinToString(" AND ")

    private fun has(alias: String) =
        "EXISTS (SELECT 1 FROM json_each($alias.keywords) k JOIN json_each(w.value) s ON s.value = k.value)"

    /**
     * For each of the [keywords] how the photos in the store spell it, as a list for SQLite's `json_each`: its own
     * functions tell `Ä` and `ä` apart.
     */
    internal fun spellings(connection: SQLiteConnection): String {
        val used =
            connection
                .query("SELECT DISTINCT k.value FROM assets a, json_each(a.keywords) k WHERE a.keywords <> '[]'") {
                    it.getText(0)
                }.groupBy(::keyOf)
        return JsonArray(keywords.map { JsonArray(used[keyOf(it)].orEmpty().map(::JsonPrimitive)) }).toString()
    }

    public companion object {
        public val ANY: LabelFilter = LabelFilter()
    }
}

/** The most characters a keyword has, counted as Unicode does. */
private const val MAX_KEYWORD = 100

private val SPACES = Regex("\\s+")

/** The keyword that [typed] is, as the server would keep it; null when it cannot be one. */
public fun keywordOf(typed: CharSequence): String? {
    val name = composed(typed.replace(SPACES, " ").trim())
    val fits = name.isNotEmpty() && name.codePointCount(0, name.length) <= MAX_KEYWORD
    return name.takeIf { fits && it.none(Char::isISOControl) }
}

/** Whether two keywords are the same to the server, which looks neither at case nor at how letters are composed. */
public fun isSameKeyword(
    one: String,
    other: String,
): Boolean = keyOf(one) == keyOf(other)

/** By what keywords are compared. */
internal fun keyOf(name: String) = composed(composed(name).lowercase())

private fun composed(text: String) = Normalizer.normalize(text, Normalizer.Form.NFC)

/** Whether the server has ever told the stars and keywords of a photo. */
internal fun tellsLabels(connection: SQLiteConnection): Boolean =
    connection.query("SELECT tells_labels FROM sync_state") { it.getLong(0) }.single() == 1L

/** Keywords as the store keeps them. */
internal fun textOf(keywords: List<String>): String = JsonArray(keywords.map(::JsonPrimitive)).toString()

internal fun keywordsOf(text: String): List<String> = Json.decodeFromString(text)

/** The stars an asset of the table `assets` shows: those the server told with the last queued change on top. */
internal val SHOWN_RATING: String =
    """
    nullif(CAST(coalesce(
        (SELECT c.name FROM change_assets a JOIN changes c ON c.id = a.change_id
         WHERE a.asset_id = assets.id AND c.field = '${Field.RATING.text}' ORDER BY c.id DESC LIMIT 1),
        server_rating) AS INTEGER), 0)
    """

/** Shows the keywords of an asset as the server has them with the queued changes on top. */
internal class KeywordOverlay(
    connection: SQLiteConnection,
) : AutoCloseable {
    private val queued =
        connection.prepare(
            """
            SELECT c.name, c.value, assets.server_keywords FROM assets JOIN change_assets a ON a.asset_id = assets.id
                JOIN changes c ON c.id = a.change_id
            WHERE assets.id = ? AND c.field = '${Field.KEYWORD.text}' ORDER BY c.id
            """,
        )
    private val show = connection.prepare("UPDATE assets SET keywords = ? WHERE id = ?")

    /** The asset shows those of the server already. */
    fun apply(assetId: String) {
        queued.reset()
        queued.bind(assetId)
        var shown: List<String>? = null
        while (queued.step()) {
            val name = queued.getText(0)
            val before = shown ?: keywordsOf(queued.getText(2))
            shown = before.changed(name, belongs = queued.getLong(1) == 1L)
        }
        shown?.let { show.again(textOf(it), assetId) }
    }

    override fun close() {
        queued.close()
        show.close()
    }
}

private fun List<String>.changed(
    name: String,
    belongs: Boolean,
): List<String> {
    val has = any { isSameKeyword(it, name) }
    return when {
        has == belongs -> this
        belongs -> (this + name).sortedBy(::keyOf)
        else -> filterNot { isSameKeyword(it, name) }
    }
}

/** Gives the asset with this [key] so many [stars], none for null, and queues that. Says whether it had others. */
internal fun rate(
    connection: SQLiteConnection,
    key: Long,
    stars: Int?,
): Boolean {
    require(stars == null || stars in PhotoLabels.STARS)
    val sql = "SELECT id FROM assets WHERE key = ? AND rating IS NOT ?"
    return change(
        connection,
        Field.RATING,
        stars != null,
        "${stars ?: 0}",
        connection.query(sql, key, stars) { it.getText(0) },
    )
}

/**
 * Says whether the [keyword] [belongs] to the asset with this [key] and queues that. Says whether that is news: one that is
 * there already keeps its spelling.
 */
internal fun label(
    connection: SQLiteConnection,
    key: Long,
    keyword: String,
    belongs: Boolean,
): Boolean {
    val ids =
        connection
            .query("SELECT id, keywords FROM assets WHERE key = ?", key) { it.getText(0) to keywordsOf(it.getText(1)) }
            .filter { (_, has) -> has.any { isSameKeyword(it, keyword) } != belongs }
            .map { it.first }
    return change(connection, Field.KEYWORD, belongs, keyword, ids)
}

private fun change(
    connection: SQLiteConnection,
    field: Field,
    value: Boolean,
    name: String,
    ids: List<String>,
): Boolean {
    if (ids.isEmpty()) return false
    insert(connection, field, value, name = name, assetIds = ids)
    apply(connection, ids)
    return true
}

/** The keywords of what the library shows, the one with the most photos first. */
internal fun readKeywords(connection: SQLiteConnection): List<String> =
    connection
        .query(
            """
            SELECT k.value, count(*) FROM assets a JOIN json_each(a.keywords) k
            WHERE a.keywords <> '[]' AND ${TimelineView.LIBRARY.shown("a")} GROUP BY k.value ORDER BY 2 DESC, 1
            """,
        ) { it.getText(0) to it.getLong(1) }
        .groupBy { (name) -> keyOf(name) }
        .values
        .sortedByDescending { spellings -> spellings.sumOf { it.second } }
        .map { spellings -> spellings.first().first }
