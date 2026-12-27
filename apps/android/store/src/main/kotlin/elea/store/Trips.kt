package elea.store

import androidx.sqlite.SQLiteConnection
import kotlinx.serialization.SerialName
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.buildJsonObject
import kotlinx.serialization.json.contentOrNull
import kotlinx.serialization.json.decodeFromJsonElement
import kotlinx.serialization.json.jsonPrimitive
import kotlinx.serialization.json.put
import java.time.LocalDate

/** Where most of a trip was. */
@Serializable
public sealed class Destination {
    /** The city with at least half of it, by its name and by the [german] one when that is another. */
    @Serializable
    @SerialName("city")
    public data class City(
        val name: String,
        @SerialName("de") val german: String? = null,
    ) : Destination()

    /** The division of a country with at least half of it. */
    @Serializable
    @SerialName("region")
    public data class Region(
        val name: String,
        @SerialName("de") val german: String? = null,
    ) : Destination()

    /** The countries by their ISO codes, the one with the most first. */
    @Serializable
    @SerialName("countries")
    public data class Countries(
        val countryCodes: List<String>,
    ) : Destination()
}

/** An unbroken run of photos and videos away from home, which the server finds. */
public data class Trip(
    val id: String,
    /** What the user called it. */
    val name: String?,
    /** Whether the user does not want it among the others. */
    val isHidden: Boolean,
    /** What to call it without a name; null when that is not known. */
    val destination: Destination?,
    val firstDay: LocalDate,
    val lastDay: LocalDate,
    /** A stack counts once. */
    val count: Int,
    /** The newest of it. */
    val cover: Cover,
)

/** What a user does to one of their trips. */
public sealed class TripChange {
    public abstract val trip: String

    /** Gives it a [name] of 1 to 100 characters, or takes that away. */
    public data class Rename(
        override val trip: String,
        val name: String?,
    ) : TripChange()

    /** Leaves it out where the trips are listed, or shows it there again. */
    public data class Hide(
        override val trip: String,
        val hidden: Boolean,
    ) : TripChange()
}

/** A trip as the server tells of it. What it holds the phone finds out by itself. */
@Serializable
internal data class ToldTrip(
    val id: String,
    val name: String? = null,
    val hidden: Boolean,
    val destination: JsonElement? = null,
    val parts: List<Part>,
) {
    /** From when to when somebody was on it, to the second. */
    @Serializable
    data class Part(
        val contributorId: String,
        @Serializable(WallClockText::class) val from: Long,
        @Serializable(WallClockText::class) val to: Long,
    ) {
        /** What was taken within the last second belongs to it. */
        val last: Long get() = to + 999
    }
}

/** The condition for an asset, by its [alias] in SQL, to be of the trip `?6`: its parts say who took it when. */
internal fun ofTrip(alias: String): String =
    """
    $alias.taken_at BETWEEN $TRIP_SPAN AND ${has(alias, Trait.TAKEN_BY_CONTRIBUTOR)}
    AND $alias.capture_source IS NOT NULL AND EXISTS (
        SELECT 1 FROM trip_parts p WHERE p.trip_id = ?6 AND p.contributor_id = $alias.contributor_id
            AND $alias.taken_at BETWEEN p.first AND p.last)
    """

/** From when to when anybody was on the trip `?6`, by which SQLite finds the few photos of it. */
internal const val TRIP_SPAN =
    "(SELECT min(first) FROM trip_parts WHERE trip_id = ?6) AND (SELECT max(last) FROM trip_parts WHERE trip_id = ?6)"

/** Keeps the trips the server [told] sync number [sync], the latest first; says whether that is news. */
internal fun keepTrips(
    connection: SQLiteConnection,
    told: List<ToldTrip>,
    sync: Long,
): Boolean {
    val letGo = ToldList.TRIPS.letGo(connection, sync)
    val list = JSON.encodeToString(told)
    if (connection.query("SELECT list FROM trips") { it.getText(0) }.firstOrNull() == list) return letGo
    connection.run("DELETE FROM trips")
    connection.run("DELETE FROM trip_parts")
    connection.run("INSERT INTO trips (list) VALUES (?)", list)
    connection.prepare("INSERT INTO trip_parts VALUES (?, ?, ?, ?)").use { insert ->
        told.forEach { trip -> trip.parts.forEach { insert.again(trip.id, it.contributorId, it.from, it.last) } }
    }
    return true
}

/** The trips with the queued changes on top, the latest first. */
private fun readToldTrips(connection: SQLiteConnection): List<ToldTrip> {
    val told = connection.query("SELECT list FROM trips") { it.getText(0) }.firstOrNull() ?: return emptyList()
    val changes =
        connection.query(
            "SELECT field, value, name FROM changes WHERE field IN (?, ?) ORDER BY id",
            Field.TRIP_NAME.text,
            Field.TRIP_HIDDEN.text,
        ) { Triple(it.getText(0) == Field.TRIP_NAME.text, it.getLong(1) == 1L, bodyOf(it.getText(2))) }
    return JSON.decodeFromString<List<ToldTrip>>(told).map { trip ->
        changes
            .filter { (_, _, body) -> body.getValue("tripId").jsonPrimitive.content == trip.id }
            .fold(trip) { now, (names, value, body) ->
                if (names) now.copy(name = body["name"]?.jsonPrimitive?.contentOrNull) else now.copy(hidden = value)
            }
    }
}

/** The trips of which [scope] shows something, the latest first. */
internal fun readTrips(
    connection: SQLiteConnection,
    scope: Scope,
): List<Trip> {
    val told = readToldTrips(connection)
    if (told.isEmpty()) return emptyList()
    val shared = sharedLibrary(connection)
    return connection.prepare(tripSummary(scope)).use { row ->
        told.mapNotNull { trip ->
            row.reset()
            row.bind(shared)
            row.bindText(6, trip.id)
            if (!row.step()) return@mapNotNull null
            Trip(
                id = trip.id,
                name = trip.name,
                isHidden = trip.hidden,
                destination = trip.destination?.let(::destinationOf),
                firstDay = dayOf(trip.parts.minOf { it.from }),
                lastDay = dayOf(trip.parts.maxOf { it.last }),
                count = row.getLong(0).toInt(),
                cover = Cover(row.getLong(1), if (row.isNull(2)) null else row.getBlob(2)),
            )
        }
    }
}

/** Selects how much [scope] shows of the trip `?6` and the newest of it. */
internal fun tripSummary(scope: Scope): String {
    val nearby = "SELECT stack_id FROM assets WHERE taken_at BETWEEN $TRIP_SPAN AND stack_id IS NOT NULL"
    val shows = shownIn(TimelineView.LIBRARY, scope, ANY_TRIP)
    return """
        ${selectStacked("count(*) OVER (), a.key, a.thumbhash", shows, stacks = "a.stack_id IN ($nearby)")}
            AND a.taken_at BETWEEN $TRIP_SPAN
        ORDER BY a.taken_at DESC, a.id DESC LIMIT 1
        """
}

/** Which one is bound as `?6`. */
private val ANY_TRIP = Subject(trip = "")

/** Null for one that only a later app knows. */
private fun destinationOf(told: JsonElement): Destination? =
    try {
        JSON.decodeFromJsonElement<Destination>(told)
    } catch (_: SerializationException) {
        null
    }

/** Shows [change] and queues it for the server; says whether it changes anything. */
internal fun enqueue(
    connection: SQLiteConnection,
    change: TripChange,
): Boolean {
    val trip = readToldTrips(connection).firstOrNull { it.id == change.trip } ?: return false
    val body =
        buildJsonObject {
            put("tripId", trip.id)
            when (change) {
                is TripChange.Rename -> if (change.name != null) put("name", change.name)
                is TripChange.Hide -> put("hidden", change.hidden)
            }
        }.toString()
    when (change) {
        is TripChange.Rename -> {
            if (change.name == trip.name) return false
            insert(connection, Field.TRIP_NAME, change.name != null, name = body)
        }

        is TripChange.Hide -> {
            if (change.hidden == trip.hidden) return false
            insert(connection, Field.TRIP_HIDDEN, change.hidden, name = body)
        }
    }
    return true
}

/** The queued change of a trip as the command `POST /api/commands` takes. */
internal fun QueuedChange.tripCommand(): JsonObject =
    buildJsonObject {
        put("type", if (field == Field.TRIP_NAME) "renameTrip" else "setTripHidden")
        bodyOf(checkNotNull(name)).forEach { (name, value) -> put(name, value) }
    }

private val JSON =
    Json {
        ignoreUnknownKeys = true
        classDiscriminator = "kind"
    }
