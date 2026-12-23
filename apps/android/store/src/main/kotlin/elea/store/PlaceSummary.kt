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

/** The places of what the library shows of [scope], the one with the most first. */
internal fun readPlaces(
    connection: SQLiteConnection,
    scope: Scope,
): List<PlaceSummary> =
    connection.query(
        // Beside max(), SQLite takes the other columns from the row that has it.
        """
        ${selectStacked(PLACE_COLUMNS, shownIn(TimelineView.LIBRARY, scope))} AND a.place_id IS NOT NULL
        GROUP BY a.place_id ORDER BY count(*) DESC, a.city, a.place_id
        """,
        sharedLibrary(connection),
    ) { row ->
        PlaceSummary(
            id = row.getLong(0),
            place = Place(row.getText(1), row.textOrNull(2), row.getText(3)),
            latitude = row.getDouble(4),
            longitude = row.getDouble(5),
            count = row.getLong(6).toInt(),
            cover = Cover(row.getLong(7), if (row.isNull(8)) null else row.getBlob(8)),
        )
    }
