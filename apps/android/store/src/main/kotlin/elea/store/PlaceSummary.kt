package elea.store

import androidx.sqlite.SQLiteConnection

/** A place and what the library has from there. */
public class PlaceSummary(
    /** Its number at GeoNames. */
    public val id: Long,
    public val place: Place,
    /** Where the place is, not where the photos were taken. */
    public val latitude: Double,
    public val longitude: Double,
    public val count: Int,
    /** The newest photo or video from there. */
    public val cover: Cover,
)

private const val PLACE_COLUMNS =
    """
    a.place_id, a.city, a.region, a.country_code, a.latitude, a.longitude, count(*), a.key, a.thumbhash,
    max(a.taken_at)
    """

/** What the place with this [id] is called in German; null when that is the same. */
internal fun germanNames(
    connection: SQLiteConnection,
    id: Long,
): PlaceNames? =
    connection
        .query("SELECT city, region FROM german_places WHERE id = ?", id) {
            PlaceNames(it.getText(0), it.textOrNull(1))
        }.firstOrNull()

/** What places are called in German, by their ids. */
private fun germanNames(connection: SQLiteConnection): Map<Long, PlaceNames> =
    connection
        .query("SELECT id, city, region FROM german_places") {
            it.getLong(0) to PlaceNames(it.getText(1), it.textOrNull(2))
        }.toMap()

/** The cities of the [places], which has an id and a city in each row, by that id. */
internal fun cityNames(
    connection: SQLiteConnection,
    places: String,
    vararg values: Any?,
): Map<Long, CityName> {
    val german = germanNames(connection)
    return connection
        .query(places, *values) { it.getLong(0) to it.getText(1) }
        .associate { (id, city) -> id to CityName(city, german[id]?.city) }
}

/** Keeps what places are called in German, as the server says it. */
internal class GermanPlaces(
    connection: SQLiteConnection,
) : AutoCloseable {
    private val names =
        connection.prepare(
            """
            INSERT INTO german_places (id, city, region) VALUES (?, ?, ?)
            ON CONFLICT (id) DO UPDATE SET city = excluded.city, region = excluded.region
            """,
        )
    private val none = connection.prepare("DELETE FROM german_places WHERE id = ?")

    /** Every photo of a place names it, so only the first of many writes. */
    private val said = HashSet<Long>()

    fun put(
        id: Long,
        german: PlaceNames?,
    ) {
        if (!said.add(id)) return
        if (german == null) none.again(id) else names.again(id, german.city, german.region)
    }

    override fun close() = listOf(names, none).forEach { it.close() }
}

/** The places of what the library shows of [scope], the one with the most first. */
internal fun readPlaces(
    connection: SQLiteConnection,
    scope: Scope,
): List<PlaceSummary> {
    val german = germanNames(connection)
    return connection.query(
        // Beside max(), SQLite takes the other columns from the row that has it.
        """
        ${selectStacked(PLACE_COLUMNS, shownIn(TimelineView.LIBRARY, scope))} AND a.place_id IS NOT NULL
        GROUP BY a.place_id ORDER BY count(*) DESC, a.city, a.place_id
        """,
        sharedLibrary(connection),
    ) { row ->
        PlaceSummary(
            id = row.getLong(0),
            place = Place(row.getText(1), row.textOrNull(2), row.getText(3), german[row.getLong(0)]),
            latitude = row.getDouble(4),
            longitude = row.getDouble(5),
            count = row.getLong(6).toInt(),
            cover = Cover(row.getLong(7), if (row.isNull(8)) null else row.getBlob(8)),
        )
    }
}
