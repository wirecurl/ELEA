package elea.store

import androidx.sqlite.SQLiteConnection
import androidx.sqlite.SQLiteStatement
import elea.core.ApiException
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonObjectBuilder
import kotlinx.serialization.json.add
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.put
import kotlinx.serialization.json.putJsonArray
import java.time.LocalDateTime
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter

/** When something was taken. */
public data class Moment(
    /** The wall clock where it was taken, in milliseconds as if it were UTC. */
    val local: Long,
    /** How far that was from UTC; null when nobody knows. */
    val offsetSeconds: Int?,
)

/** A place the server knows, by its [id]. */
public data class KnownPlace(
    val id: Long,
    val place: Place,
    val position: Coordinates,
)

/** What a user says about when or where photos were taken. Their files stay as they are. */
public sealed class Correction {
    public sealed class Time : Correction() {
        /** What it makes of the [moment] something was taken at; null when there is none to change. */
        public abstract fun of(moment: Moment?): Moment?
    }

    /** One time for all. */
    public data class SetTime(
        /** To the nanosecond, as the server keeps it. */
        val local: LocalDateTime,
        val offsetSeconds: Int?,
    ) : Time() {
        override fun of(moment: Moment?): Moment = Moment(local.toInstant(ZoneOffset.UTC).toEpochMilli(), offsetSeconds)
    }

    /** So many [seconds] later, or earlier with less than none: the distances between the photos stay. */
    public data class ShiftTime(
        val seconds: Long,
    ) : Time() {
        override fun of(moment: Moment?): Moment? = moment?.copy(local = moment.local + seconds * SECOND)
    }

    /** Another offset from UTC for the same wall clock. */
    public data class SetOffset(
        val offsetSeconds: Int,
    ) : Time() {
        override fun of(moment: Moment?): Moment? = moment?.copy(offsetSeconds = offsetSeconds)
    }

    public sealed class Location : Correction()

    /** They were taken at this [position]; the [place] there is known when the user chose it by name. */
    public data class SetLocation(
        val position: Coordinates,
        val place: KnownPlace? = null,
    ) : Location()

    /** Nobody knows where. */
    public data object RemoveLocation : Location()
}

private const val SECOND = 1000L

/** The first day a photo can be from, before there were any. */
public val EARLIEST_CAPTURE: LocalDateTime = LocalDateTime.of(1800, 1, 1, 0, 0)

/** The wall clock can be up to 14 hours ahead of UTC; the server grants a day. */
private const val AHEAD = 24 * 60 * 60 * SECOND

/** Whether the server takes a wall clock at the instant [now]: from 1800 to tomorrow. */
public fun isPlausible(
    local: Long,
    now: Long,
): Boolean = local in EARLIEST_CAPTURE.toInstant(ZoneOffset.UTC).toEpochMilli()..now + AHEAD

/** Where an asset was taken by a correction the server has yet to confirm. */
public sealed interface QueuedLocation {
    public data class At(
        val position: Coordinates,
    ) : QueuedLocation

    /** Nowhere, since the location was removed. */
    public data object None : QueuedLocation

    /** Where it was before a correction that was taken back. */
    public data object AsBefore : QueuedLocation
}

/** What takes corrections back. */
public class CorrectionUndo internal constructor(
    internal val field: Field,
    internal val done: List<Done>,
) {
    /** A command, and what each asset showed before and after it. */
    internal class Done(
        val command: String,
        val assets: List<Replaced>,
    )

    internal class Replaced(
        val asset: String,
        val before: Taken,
        val after: Taken,
    )

    /** How many assets were corrected. */
    public val count: Int get() = done.sumOf { it.assets.size }
}

/** What came of going back to what the files say. */
public class ResetOutcome(
    /** Null when it changed nothing. */
    public val undo: CorrectionUndo?,
    /** Why the server did not do it, or not for all. */
    public val failure: ApiException?,
)

/** When and where an asset was taken, as the columns of the table `assets` have it. */
internal data class Taken(
    val at: Long,
    val offsetSeconds: Int?,
    /** Null when nothing says when it was taken; it is placed by when it was added then. */
    val source: String?,
    val placeId: Long?,
    val city: String?,
    val region: String?,
    val countryCode: String?,
    val latitude: Double?,
    val longitude: Double?,
) {
    fun takenAt(moment: Moment) =
        copy(
            at = moment.local,
            offsetSeconds = moment.offsetSeconds,
            // As the server marks it.
            source = (if (moment.offsetSeconds == null) CaptureSource.LOCAL else CaptureSource.OFFSET).text,
        )

    fun withTimeOf(other: Taken) = copy(at = other.at, offsetSeconds = other.offsetSeconds, source = other.source)

    fun takenIn(place: KnownPlace?) =
        copy(
            placeId = place?.id,
            city = place?.place?.city,
            region = place?.place?.region,
            countryCode = place?.place?.countryCode,
            latitude = place?.position?.latitude,
            longitude = place?.position?.longitude,
        )

    fun withPlaceOf(other: Taken) = other.withTimeOf(this)

    val moment: Moment? get() = if (source == null) null else Moment(at, offsetSeconds)

    val values: Array<Any?>
        get() = arrayOf(at, offsetSeconds, source, placeId, city, region, countryCode, latitude, longitude)

    companion object {
        const val COLUMNS =
            "taken_at, offset_seconds, capture_source, place_id, city, region, country_code, latitude, longitude"

        /** Reads the [COLUMNS] of a [row] from the one numbered [first] on. */
        fun of(
            row: SQLiteStatement,
            first: Int = 0,
        ) = Taken(
            at = row.getLong(first),
            offsetSeconds = row.intOrNull(first + 1),
            source = row.textOrNull(first + 2),
            placeId = row.longOrNull(first + 3),
            city = row.textOrNull(first + 4),
            region = row.textOrNull(first + 5),
            countryCode = row.textOrNull(first + 6),
            latitude = row.doubleOrNull(first + 7),
            longitude = row.doubleOrNull(first + 8),
        )
    }
}

private val Correction.field: Field
    get() =
        when (this) {
            is Correction.SetTime -> Field.CAPTURE_TIME
            is Correction.ShiftTime -> Field.CAPTURE_SHIFT
            is Correction.SetOffset -> Field.CAPTURE_OFFSET
            is Correction.Location -> Field.LOCATION
        }

/** What a [correction] makes of what an asset shows. */
private fun Taken.corrected(correction: Correction): Taken =
    when (correction) {
        is Correction.Time -> correction.of(moment)?.let(::takenAt) ?: this
        is Correction.SetLocation -> takenIn(correction.place)
        Correction.RemoveLocation -> takenIn(place = null)
    }

/** What [correctionOf] reads of a change `c` [WITH_CORRECTION]. */
internal const val CORRECTION_COLUMNS =
    "c.field, c.value, k.local, k.seconds, k.latitude, k.longitude, k.place_id, k.city, k.region, k.country_code"

/** How many [CORRECTION_COLUMNS] there are. */
private const val CORRECTION_SIZE = 10

/** Joins the change `c` with what it says as a correction, as `k`. */
internal const val WITH_CORRECTION = "LEFT JOIN change_corrections k ON k.change_id = c.id"

/** Writes what [correction] says to the queued [change]. */
internal fun describe(
    connection: SQLiteConnection,
    change: Long,
    correction: Correction,
) {
    val location = correction as? Correction.SetLocation
    val place = location?.place
    connection.run(
        """
        INSERT INTO change_corrections
            (change_id, local, seconds, latitude, longitude, place_id, city, region, country_code)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        """,
        change,
        (correction as? Correction.SetTime)?.local?.let(LOCAL_TIME::format),
        when (correction) {
            is Correction.SetTime -> correction.offsetSeconds
            is Correction.ShiftTime -> correction.seconds
            is Correction.SetOffset -> correction.offsetSeconds
            is Correction.Location -> null
        },
        location?.position?.latitude,
        location?.position?.longitude,
        place?.id,
        place?.place?.city,
        place?.place?.region,
        place?.place?.countryCode,
    )
    if (place != null) GermanPlaces(connection).use { it.put(place.id, place.place.german) }
}

/** The correction in the [CORRECTION_COLUMNS] of a [row] from the one numbered [first] on; null for another change. */
internal fun correctionOf(
    row: SQLiteStatement,
    first: Int,
): Correction? =
    when (row.getText(first)) {
        Field.CAPTURE_TIME.text -> {
            Correction.SetTime(LocalDateTime.parse(row.getText(first + 2)), row.intOrNull(first + 3))
        }

        Field.CAPTURE_SHIFT.text -> {
            Correction.ShiftTime(row.getLong(first + 3))
        }

        Field.CAPTURE_OFFSET.text -> {
            Correction.SetOffset(row.getLong(first + 3).toInt())
        }

        Field.LOCATION.text -> {
            if (row.getLong(first + 1) == 1L) {
                val position = Coordinates(row.getDouble(first + 4), row.getDouble(first + 5))
                val place =
                    row.longOrNull(first + 6)?.let {
                        val named = Place(row.getText(first + 7), row.textOrNull(first + 8), row.getText(first + 9))
                        KnownPlace(it, named, position)
                    }
                Correction.SetLocation(position, place)
            } else {
                Correction.RemoveLocation
            }
        }

        else -> {
            null
        }
    }

/**
 * Shows [correction] on the assets with these [keys] and queues it for the server, all or none. What it changes nothing
 * about is left out, as are what is in the trash and, unless they all get one, what has no capture time. Answers with
 * what takes it back, null when it changed nothing. Fails with [Impossible] when a time would be one the server refuses
 * at the instant [now].
 */
internal fun enqueue(
    connection: SQLiteConnection,
    correction: Correction,
    keys: LongArray,
    now: Long,
): CorrectionUndo? {
    val replaced =
        shownOf(connection, keys).mapNotNull { (id, before) ->
            val after = before.corrected(correction)
            when {
                correction is Correction.Time && after == before -> {
                    null
                }

                // The time may be right already while its source is another.
                correction is Correction.SetTime && after.moment == before.moment -> {
                    null
                }

                after.at != before.at && !isPlausible(after.at, now) -> {
                    throw Impossible("invalid_capture_time")
                }

                else -> {
                    CorrectionUndo.Replaced(id, before, after)
                }
            }
        }
    val done =
        replaced.chunked(MAX_COMMAND_ASSETS).map { chunk ->
            val command =
                insert(
                    connection,
                    correction.field,
                    value = correction != Correction.RemoveLocation,
                    assetIds = chunk.map { it.asset },
                    correction = correction,
                )
            CorrectionUndo.Done(command, chunk)
        }
    apply(connection, replaced.map { it.asset })
    return if (done.isEmpty()) null else CorrectionUndo(correction.field, done)
}

/** The ids of the assets with these [keys] that are not in the trash, and what they show. */
internal fun shownOf(
    connection: SQLiteConnection,
    keys: LongArray,
): List<Pair<String, Taken>> =
    connection.prepare("SELECT id, ${Taken.COLUMNS} FROM assets WHERE key = ? AND trashed = 0").use { find ->
        keys.distinct().mapNotNull { key ->
            find.reset()
            if (find.bind(key).step()) find.getText(0) to Taken.of(find, 1) else null
        }
    }

/** What the server did with [command] to the assets of [before], now that the store has it. */
internal fun doneSince(
    connection: SQLiteConnection,
    command: String,
    before: List<Pair<String, Taken>>,
): CorrectionUndo.Done =
    connection.prepare("SELECT ${Taken.COLUMNS} FROM assets WHERE id = ?").use { find ->
        val replaced =
            before.mapNotNull { (id, taken) ->
                find.reset()
                if (find.bind(id).step()) CorrectionUndo.Replaced(id, taken, Taken.of(find)) else null
            }
        CorrectionUndo.Done(command, replaced)
    }

/** A place as `GET /api/places/search` has it. */
@Serializable
internal class PlaceAnswer(
    val id: Long,
    val city: String,
    val region: String? = null,
    val countryCode: String,
    val latitude: Double,
    val longitude: Double,
    val de: PlaceNames? = null,
)

/** Queues what takes corrections back, and shows what was before where nothing else was said since. */
internal fun undo(
    connection: SQLiteConnection,
    undo: CorrectionUndo,
) {
    val isTime = undo.field != Field.LOCATION
    undo.done.asReversed().forEach { done ->
        val still =
            connection.prepare("SELECT ${Taken.COLUMNS} FROM assets WHERE id = ?").use { find ->
                done.assets.filter {
                    find.reset()
                    find.bind(it.asset).step() && Taken.of(find).isLike(it.after, isTime)
                }
            }
        val command =
            insert(
                connection,
                if (isTime) Field.CAPTURE_UNDO else Field.LOCATION_UNDO,
                value = false,
                name = done.command,
                assetIds = still.map { it.asset },
            )
        connection
            .prepare(
                """
                INSERT INTO restored (change_id, asset_id, ${Taken.COLUMNS})
                VALUES ((SELECT id FROM changes WHERE command_id = ?), ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
                """,
            ).use { restored -> still.forEach { restored.again(command, it.asset, *it.before.values) } }
        apply(connection, still.map { it.asset })
    }
}

private fun Taken.isLike(
    other: Taken,
    inTime: Boolean,
) = if (inTime) this == withTimeOf(other) else this == withPlaceOf(other)

/**
 * Lays the queued corrections over when and where assets were taken. What the server said is put aside in the table
 * `uncorrected` for as long as there are any, so that the many assets without one carry nothing twice.
 */
internal class CorrectionOverlay(
    private val connection: SQLiteConnection,
) : AutoCloseable {
    private val isIdle =
        connection
            .query(
                """
                SELECT EXISTS (SELECT 1 FROM uncorrected)
                    OR EXISTS (SELECT 1 FROM changes WHERE field IN ($CORRECTIONS))
                """,
            ) { it.getLong(0) }
            .single() == 0L
    private val statements = ArrayList<SQLiteStatement>()

    private fun prepared(sql: String) = lazy { connection.prepare(sql).also(statements::add) }

    private val forget by prepared("DELETE FROM uncorrected WHERE asset_id = ?")
    private val queued by prepared(
        """
        SELECT $CORRECTION_COLUMNS, r.taken_at, r.offset_seconds, r.capture_source, r.place_id, r.city, r.region,
            r.country_code, r.latitude, r.longitude
        FROM change_assets a JOIN changes c ON c.id = a.change_id $WITH_CORRECTION
            LEFT JOIN restored r ON r.change_id = a.change_id AND r.asset_id = a.asset_id
        WHERE a.asset_id = ? AND c.field IN ($CORRECTIONS) ORDER BY c.id
        """,
    )
    private val putAside by prepared(
        """
        INSERT OR IGNORE INTO uncorrected (asset_id, ${Taken.COLUMNS})
        SELECT id, ${Taken.COLUMNS} FROM assets WHERE id = ?
        """,
    )
    private val aside by prepared("SELECT ${Taken.COLUMNS} FROM uncorrected WHERE asset_id = ?")
    private val show by prepared("UPDATE assets SET (${Taken.COLUMNS}) = (?, ?, ?, ?, ?, ?, ?, ?, ?) WHERE id = ?")

    /** The server has just said anew when and where the asset was taken. */
    fun arrived(assetId: String) {
        if (!isIdle) forget.again(assetId)
    }

    fun apply(assetId: String) {
        if (isIdle) return
        queued.reset()
        queued.bind(assetId)
        val steps = queued.rows { row -> stepOf(row) }
        if (steps.isNotEmpty()) putAside.again(assetId)
        aside.reset()
        if (!aside.bind(assetId).step()) return
        val shown = steps.fold(Taken.of(aside)) { taken, step -> step(taken) }
        aside.reset()
        show.again(*shown.values, assetId)
        if (steps.isEmpty()) forget.again(assetId)
    }

    private fun stepOf(row: SQLiteStatement): (Taken) -> Taken {
        correctionOf(row, 0)?.let { correction -> return { it.corrected(correction) } }
        val before = Taken.of(row, CORRECTION_SIZE)
        return if (row.getText(0) == Field.CAPTURE_UNDO.text) {
            { it.withTimeOf(before) }
        } else {
            { it.withPlaceOf(before) }
        }
    }

    override fun close() = statements.forEach { it.close() }

    private companion object {
        val CORRECTIONS = Field.entries.filter { it.isOfCorrections }.joinToString { "'${it.text}'" }
    }
}

/** Where the asset with this [id] was taken by the last queued correction of that; null without one. */
internal fun readQueuedLocation(
    connection: SQLiteConnection,
    id: String,
): QueuedLocation? =
    connection
        .query(
            """
            SELECT $CORRECTION_COLUMNS FROM change_assets a JOIN changes c ON c.id = a.change_id $WITH_CORRECTION
            WHERE a.asset_id = ? AND c.field IN ('${Field.LOCATION.text}', '${Field.LOCATION_UNDO.text}')
            ORDER BY c.id DESC LIMIT 1
            """,
            id,
        ) { row ->
            when (val correction = correctionOf(row, 0)) {
                is Correction.SetLocation -> QueuedLocation.At(correction.position)
                Correction.RemoveLocation -> QueuedLocation.None
                else -> QueuedLocation.AsBefore
            }
        }.firstOrNull()

/** Whether a correction of when the asset with this [id] was taken is queued. */
internal fun isTimeQueued(
    connection: SQLiteConnection,
    id: String,
): Boolean =
    connection
        .query(
            """
            SELECT 1 FROM change_assets JOIN changes ON id = change_id
            WHERE asset_id = ? AND field IN (${TIMES.joinToString { "'${it.text}'" }}) LIMIT 1
            """,
            id,
        ) { }
        .isNotEmpty()

private val TIMES = listOf(Field.CAPTURE_TIME, Field.CAPTURE_SHIFT, Field.CAPTURE_OFFSET, Field.CAPTURE_UNDO)

/** Nanoseconds in full, which the server asks for; Java leaves out what is zero. */
internal val LOCAL_TIME: DateTimeFormatter = DateTimeFormatter.ofPattern("uuuu-MM-dd'T'HH:mm:ss.nnnnnnnnn")

/** The queued correction as the command `POST /api/commands` takes. */
internal fun QueuedChange.correctionCommand(): JsonObject =
    buildJsonObject {
        when (val correction = correction) {
            is Correction.SetTime -> {
                put("type", "setCaptureTime")
                put("local", LOCAL_TIME.format(correction.local))
                put("offsetSeconds", correction.offsetSeconds)
            }

            is Correction.ShiftTime -> {
                put("type", "shiftCaptureTime")
                put("seconds", correction.seconds)
            }

            is Correction.SetOffset -> {
                put("type", "setCaptureOffset")
                put("offsetSeconds", correction.offsetSeconds)
            }

            is Correction.SetLocation -> {
                put("type", "setLocation")
                put("latitude", correction.position.latitude)
                put("longitude", correction.position.longitude)
            }

            Correction.RemoveLocation -> {
                put("type", "removeLocation")
            }

            null -> {
                put("type", "undoCorrection")
                put("commandId", name)
            }
        }
        if (correction != null) putAssets(assetIds)
    }

/** Has the server go back to what the files say about when, or [ofLocation] where, the assets were taken. */
internal fun resetCommand(
    ofLocation: Boolean,
    assetIds: List<String>,
): JsonObject =
    buildJsonObject {
        put("type", if (ofLocation) "resetLocation" else "resetCaptureTime")
        putAssets(assetIds)
    }

private fun JsonObjectBuilder.putAssets(ids: List<String>) {
    putJsonArray("assetIds") { ids.forEach { add(it) } }
}
