package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.execSQL
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import java.time.LocalDate

/** What an asset is. */
public enum class Kind(
    /** As the server calls it. */
    public val key: String,
) {
    IMAGE("image"),
    VIDEO("video"),
}

/** What to look for in the pictures, and the filters that narrow it. */
public data class SearchQuery(
    val text: String,
    val scope: Scope = Scope.ALL,
    /** Only photos or only videos. */
    val kind: Kind? = null,
    val favourites: Boolean = false,
    /** The archive instead of the library. */
    val archived: Boolean = false,
    /**
     * Only what was taken at a place, shows people, is in a collection or has stars or keywords. The server takes
     * [MAX_PEOPLE] and [MAX_KEYWORDS].
     */
    val subject: Subject = Subject.ANY,
    /** The first and the last day. */
    val from: LocalDate? = null,
    val to: LocalDate? = null,
) {
    /** The same text in all there is. */
    val unfiltered: SearchQuery get() = SearchQuery(text)

    val isFiltered: Boolean get() = this != unfiltered

    /** The view whose assets the results are. */
    val view: TimelineView
        get() =
            when {
                archived -> TimelineView.ARCHIVE
                favourites -> TimelineView.FAVOURITES
                else -> TimelineView.LIBRARY
            }

    /** The condition for what the filters leave of the [view], by the [alias] of an asset or a file on the phone in SQL. */
    internal fun matches(alias: String): String =
        listOfNotNull(
            kind?.let { "$alias.is_video = ${if (it == Kind.VIDEO) 1 else 0}" },
            "$alias.favourite = 1".takeIf { favourites },
            from?.let { "$alias.taken_at >= ${it.toEpochDay() * DAY}" },
            to?.let { "$alias.taken_at < ${(it.toEpochDay() + 1) * DAY}" },
        ).ifEmpty { listOf("TRUE") }.joinToString(" AND ")

    /** The body of `POST /api/search`. */
    internal fun body(
        offset: Int,
        limit: Int,
    ): JsonObject =
        buildJsonObject {
            put("text", text.trim())
            put("scope", scope.key)
            kind?.let { put("kind", it.key) }
            put("favourites", favourites)
            put("archived", archived)
            subject.place?.let { put("place", it) }
            // Only when it is set, as a server from before refuses what it does not know.
            subject.collection?.let { put("collection", it.key) }
            with(subject.labels) {
                stars?.let { put("rating", it) }
                if (unrated) put("unrated", true)
                if (keywords.isNotEmpty()) putJsonArray("keywords") { keywords.forEach { add(it) } }
                if (keywords.isNotEmpty() && match == KeywordsMatch.ANY) put("keywordsMatch", "any")
            }
            if (subject.people.isNotEmpty()) putJsonArray("people") { subject.people.forEach { add(it) } }
            from?.let { put("from", it.toString()) }
            to?.let { put("to", it.toString()) }
            put("offset", offset)
            put("limit", limit)
        }

    public companion object {
        /** The longest text the server takes. */
        public const val MAX_TEXT: Int = 300

        /** The most people a search takes. */
        public const val MAX_PEOPLE: Int = 10

        /** The most keywords. */
        public const val MAX_KEYWORDS: Int = 10
    }
}

/** Some results of a search, the best first, by the ids the server has for them. */
public class SearchPage(
    public val ids: List<String>,
    /** How many there are in all. */
    public val total: Int,
    /** The rows of text by which some of them were found, by their ids. */
    public val texts: Map<String, List<FoundRow>> = emptyMap(),
    public val pictures: PictureSearch = PictureSearch.SEARCHED,
)

/** Where a row of text is from by which an asset was found. */
public enum class FoundIn(
    internal val text: String,
) {
    CAPTION("caption"),
    FILE_NAME("fileName"),
    PHOTO("photo"),
    CAMERA("camera"),
    KEYWORD("keyword"),
}

/** A row of text that holds what was looked for; its [parts] one after the other are the row, with its spaces. */
public data class FoundRow(
    val source: FoundIn,
    val parts: List<FoundPart>,
)

/** Some characters of a row, and whether they are what was [found]. */
@Serializable
public data class FoundPart(
    val text: String,
    val found: Boolean,
)

/** Whether a search looked at what the photos show, or why only at texts. */
public enum class PictureSearch(
    internal val text: String,
) {
    SEARCHED("searched"),
    DISABLED("disabled"),
    NOT_READY("notReady"),
    UNAVAILABLE("unavailable"),
}

/** Sources and states are texts here, as a newer server may have others. */
@Serializable
internal class SearchAnswer(
    val assets: List<Result>,
    val total: Int,
    val texts: List<Text> = emptyList(),
    val pictures: String? = null,
) {
    @Serializable
    class Result(
        val id: String,
    )

    @Serializable
    class Text(
        val assetId: String,
        val rows: List<Row>,
        val keyword: List<FoundPart> = emptyList(),
    )

    @Serializable
    class Row(
        val source: String,
        val parts: List<FoundPart>,
    )

    fun page(): SearchPage =
        SearchPage(
            assets.map { it.id },
            total,
            texts.associate { it.assetId to rowsOf(it) }.filterValues { it.isNotEmpty() },
            PictureSearch.entries.firstOrNull { it.text == pictures } ?: PictureSearch.SEARCHED,
        )

    private fun rowsOf(text: Text) =
        text.rows.mapNotNull(::rowOf) +
            listOfNotNull(text.keyword.takeIf { it.isNotEmpty() }?.let { FoundRow(FoundIn.KEYWORD, it) })

    private fun rowOf(row: Row) = FoundIn.entries.firstOrNull { it.text == row.source }?.let { FoundRow(it, row.parts) }
}

/** What the store has of the results of a search. */
public class Found(
    /** Those that still belong to the results, in the order of the server. */
    public val timeline: Timeline,
    /** How many have not arrived in the store yet. */
    public val unknown: Int,
)

/** The [ids] for SQLite's `json_each`. */
internal fun jsonOf(ids: List<String>): String = JsonArray(ids.map(::JsonPrimitive)).toString()

/** The [keys] for SQLite's `json_each`. */
internal fun jsonOf(keys: Collection<Long>): String = JsonArray(keys.map(::JsonPrimitive)).toString()

/**
 * The assets with these [ids] in this order, without those a change has since taken out of the results of [query]. Each
 * is the photo of its stack that matches best, which the server has chosen.
 */
internal fun readFound(
    connection: SQLiteConnection,
    ids: List<String>,
    query: SearchQuery,
): Found {
    val favourite = if (query.favourites) "AND a.favourite = 1" else ""
    val shown = "${query.view.shown("a")} $favourite ${within(query.scope)} ${query.subject.shown("a")}"
    val rows = TimelineRows(ids.size)
    val ranks = ArrayList<Int>(ids.size)
    var unknown = 0
    val sql =
        """
        WITH stacked AS MATERIALIZED (
            SELECT a.stack_id, a.library_id, count(*) AS photos FROM assets a
            WHERE a.stack_id IN (SELECT f.stack_id FROM json_each(?2) i JOIN assets f ON f.id = i.value)
                AND ${shownIn(query.view, query.scope, query.subject)}
            GROUP BY a.stack_id, a.library_id
        )
        SELECT ${timelineColumns(STACKED_PHOTOS)}, a.key IS NULL, $shown, j.key
        FROM json_each(?2) j LEFT JOIN assets a ON a.id = j.value
            LEFT JOIN stacked m ON m.stack_id = a.stack_id AND m.library_id = a.library_id
        ORDER BY j.key
        """
    connection.prepare(sql).use { row ->
        row.bind(sharedLibrary(connection), jsonOf(ids))
        query.subject.bindTo(row, connection)
        while (row.step()) {
            if (row.getLong(TIMELINE_COLUMNS) == 1L) {
                unknown += 1
            } else if (row.getLong(TIMELINE_COLUMNS + 1) == 1L) {
                rows.add(row)
                ranks += row.getLong(TIMELINE_COLUMNS + 2).toInt()
            }
        }
    }
    return Found(rows.ranked(ranks.toIntArray()), unknown)
}

/** What the filters of [query] leave of its view, whatever its text is. */
internal fun readMatching(
    connection: SQLiteConnection,
    query: SearchQuery,
): Timeline = readTimeline(connection, query.view, query.scope, query.subject, matches = query::matches)

/** How many searches are remembered. */
private const val RECENT = 20

internal fun readRecentSearches(connection: SQLiteConnection): List<String> =
    connection.query("SELECT text FROM searches ORDER BY id DESC") { it.getText(0) }

/** Puts [text] first, once, and forgets the oldest. */
internal fun rememberSearch(
    connection: SQLiteConnection,
    text: String,
) {
    forgetSearch(connection, text)
    connection.run("INSERT INTO searches (text) VALUES (?)", text)
    connection.execSQL("DELETE FROM searches WHERE id NOT IN (SELECT id FROM searches ORDER BY id DESC LIMIT $RECENT)")
}

internal fun forgetSearch(
    connection: SQLiteConnection,
    text: String,
) = connection.run("DELETE FROM searches WHERE text = ?", text)
