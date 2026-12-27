package elea.store

import androidx.sqlite.SQLiteConnection

/** What [photos] have for stars and keywords, together. */
public data class LabelShares(
    val photos: Int,
    /** How many have so many stars, null for none; the most stars first. */
    val stars: List<Pair<Int?, Int>>,
    /** How many have each keyword, in alphabetical order. */
    val keywords: List<Pair<String, Int>>,
)

/** What to change about the stars and keywords of photos. What it does not name stays. */
public data class LabelChange(
    /** So many of [PhotoLabels.STARS], 0 for none; null leaves them. */
    val stars: Int? = null,
    /** Each one of [keywordOf]. */
    val add: List<String> = emptyList(),
    val remove: List<String> = emptyList(),
) {
    /** Whether it names anything. */
    public val isSet: Boolean get() = stars != null || add.isNotEmpty() || remove.isNotEmpty()
}

/** Stars and keywords that were changed, with which each photo can get back what it had. */
public class LabelUndo internal constructor(
    internal val made: List<Made>,
) {
    /** How many photos have others than before. */
    public val count: Int get() = made.size

    internal class Made(
        val asset: String,
        val before: PhotoLabels,
        val after: PhotoLabels,
    )
}

/** What came of a [LabelUndo]. */
public data class LabelsRestored(
    /** How many photos have again what they had. */
    val back: Int,
    /** How many were changed since or are gone, and stay as they are. */
    val kept: Int,
)

/** The labels of the assets that [condition] leaves of those outside the trash, by their ids. */
private fun labelsOf(
    connection: SQLiteConnection,
    condition: String,
    argument: String,
): Map<String, PhotoLabels> =
    connection
        .query("SELECT id, rating, keywords FROM assets WHERE trashed = 0 AND $condition", argument) {
            it.getText(0) to PhotoLabels(if (it.isNull(1)) null else it.getLong(1).toInt(), keywordsOf(it.getText(2)))
        }.toMap()

private fun labelsOf(
    connection: SQLiteConnection,
    keys: LongArray,
) = labelsOf(connection, "key IN (SELECT value FROM json_each(?))", jsonOf(keys.toList()))

private fun labelsOf(
    connection: SQLiteConnection,
    ids: List<String>,
) = labelsOf(connection, "id IN (SELECT value FROM json_each(?))", jsonOf(ids))

/** What the assets with these [keys] have. */
internal fun readLabelShares(
    connection: SQLiteConnection,
    keys: LongArray,
): LabelShares {
    val labels = labelsOf(connection, keys).values
    return LabelShares(
        photos = labels.size,
        stars =
            labels
                .groupingBy { it.stars }
                .eachCount()
                .toList()
                .sortedByDescending { (stars) -> stars ?: 0 },
        keywords =
            labels
                .flatMap { it.keywords }
                .groupBy(::keyOf)
                .toSortedMap()
                .values
                .map { spellings -> spellings.first() to spellings.size },
    )
}

/** Makes the [change] to the assets with these [keys] and queues it; null when they are like that already. */
internal fun relabel(
    connection: SQLiteConnection,
    change: LabelChange,
    keys: LongArray,
): LabelUndo? {
    require(change.stars == null || change.stars == 0 || change.stars in PhotoLabels.STARS)
    val before = labelsOf(connection, keys)
    if (change.stars != null) {
        val stars = change.stars.takeIf { it > 0 }
        queueStars(connection, stars, before.filterValues { it.stars != stars }.keys)
    }
    change.remove.forEach { name ->
        queueKeyword(connection, name, belongs = false, before.filterValues { it.has(name) }.keys)
    }
    change.add.forEach { name ->
        queueKeyword(connection, name, belongs = true, before.filterValues { !it.has(name) }.keys)
    }
    apply(connection, before.keys.toList())
    val after = labelsOf(connection, before.keys.toList())
    val made =
        before.mapNotNull { (asset, had) ->
            val has = after.getValue(asset)
            LabelUndo.Made(asset, had, has).takeUnless { had.isSame(has) }
        }
    return if (made.isEmpty()) null else LabelUndo(made)
}

/** Gives each asset back what it had, unless it was changed since. */
internal fun undo(
    connection: SQLiteConnection,
    undo: LabelUndo,
): LabelsRestored {
    val now = labelsOf(connection, undo.made.map { it.asset })
    val back = undo.made.filter { now[it.asset]?.isSame(it.after) == true }

    fun ids(assets: List<LabelUndo.Made>) = assets.map { it.asset }
    back
        .filter { it.before.stars != it.after.stars }
        .groupBy { it.before.stars }
        .forEach { (stars, assets) -> queueStars(connection, stars, ids(assets)) }

    fun keywords(
        belong: Boolean,
        lacking: (LabelUndo.Made) -> List<String>,
    ) = back
        .flatMap { made -> lacking(made).map { it to made } }
        .groupBy({ it.first }, { it.second })
        .forEach { (name, assets) -> queueKeyword(connection, name, belong, ids(assets)) }
    keywords(belong = false) { made -> made.after.keywords.filterNot(made.before::has) }
    keywords(belong = true) { made -> made.before.keywords.filterNot(made.after::has) }
    apply(connection, ids(back))
    return LabelsRestored(back.size, undo.made.size - back.size)
}

private fun PhotoLabels.has(keyword: String) = keywords.any { isSameKeyword(it, keyword) }

private fun PhotoLabels.isSame(other: PhotoLabels) =
    stars == other.stars && keywords.map(::keyOf).toSet() == other.keywords.map(::keyOf).toSet()

private fun queueStars(
    connection: SQLiteConnection,
    stars: Int?,
    ids: Collection<String>,
) = ids.chunked(MAX_COMMAND_ASSETS).forEach {
    insert(connection, Field.RATING, stars != null, name = "${stars ?: 0}", assetIds = it)
}

private fun queueKeyword(
    connection: SQLiteConnection,
    keyword: String,
    belongs: Boolean,
    ids: Collection<String>,
) = ids.chunked(MAX_COMMAND_ASSETS).forEach {
    insert(connection, Field.KEYWORD, belongs, name = keyword, assetIds = it)
}
