package elea.store

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.LocalDate

private val Nice = id(0x50)
private val Alps = id(0x51)

class TripsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var changes: Changes

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        changes = Changes(database)
    }

    @After
    fun close() = database.close()

    private fun apply(
        vararg assets: String,
        stacks: List<String> = emptyList(),
    ) = Mirror(database).apply(
        parsed(
            page(libraries = listOf(library(), library(SHARED, "shared")), stacks = stacks, assets = assets.toList()),
        ),
        sync = 1,
    )

    private fun trip(
        id: String = Nice,
        parts: List<String> = listOf(part()),
        name: String? = null,
        hidden: Boolean = false,
        destination: String? = """{"kind":"city","name":"Nice","de":"Nizza"}""",
    ) = """
        {"id":"$id","name":${name?.let { "\"$it\"" }},"hidden":$hidden,"destination":$destination,"parts":$parts,
         "coverAssetId":"${id(9)}","coverThumbhash":null}
        """

    private fun part(
        from: String = "2024-05-15T10:00:00",
        to: String = "2024-05-17T18:00:00",
        contributor: String = ME,
    ) = """{"contributorId":"$contributor","from":"$from","to":"$to"}"""

    private fun tell(vararg trips: String): Boolean {
        val told = LENIENT.decodeFromString<List<ToldTrip>>("${trips.toList()}")
        return database.write { keepTrips(it, told, changes.beginSync()) }
    }

    private fun trips(scope: Scope = Scope.ALL) = database.scan { readTrips(it, scope) }

    /** What the page of a trip shows, the latest first. */
    private fun shown(
        trip: String = Nice,
        scope: Scope = Scope.ALL,
    ): List<String> {
        val timeline = database.scan { readTimeline(it, TimelineView.LIBRARY, scope, Subject(trip = trip)) }
        return (0 until timeline.size).map { at ->
            database
                .look { it.query("SELECT id FROM assets WHERE key = ?", timeline.key(at)) { row -> row.getText(0) } }
                .single()
        }
    }

    private fun ids(vararg numbers: Int) = numbers.map(::id)

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun hide(number: Int) = checkNotNull(changes.hide(longArrayOf(key(number))))

    private fun sent(): JsonObject {
        val next = checkNotNull(changes.next())
        changes.sent(next.id)
        return next.command()
    }

    private fun json(text: String) = Json.parseToJsonElement(text).jsonObject

    @Test
    fun `without an answer of the server there are none`() {
        apply(asset(1, taken = "2024-05-15T12:00:00"))
        assertEquals(emptyList<Trip>(), trips())
        assertEquals(emptyList<String>(), shown())
    }

    @Test
    fun `a trip holds what was taken from its first to its last second`() {
        apply(
            asset(1, taken = "2024-05-15T09:59:59.999"),
            asset(2, taken = "2024-05-15T10:00:00"),
            asset(3, taken = "2024-05-17T18:00:00.999"),
            asset(4, taken = "2024-05-17T18:00:01"),
        )
        assertTrue(tell(trip()))

        assertEquals(ids(3, 2), shown())
        val trip = trips().single()
        assertEquals(Triple(Nice, null, Destination.City("Nice", "Nizza")), trip.run { Triple(id, name, destination) })
        assertEquals(LocalDate.of(2024, 5, 15) to LocalDate.of(2024, 5, 17), trip.firstDay to trip.lastDay)
        assertEquals(2, trip.count)
        assertEquals(
            ids(3),
            database.look { it.query("SELECT id FROM assets WHERE key = ${trip.cover.key}") { row -> row.getText(0) } },
        )
    }

    @Test
    fun `only photos somebody took themselves in their own part belong to it`() {
        val at = "2024-05-16T12:00:00"
        apply(
            asset(1, taken = at),
            asset(2, taken = at, takenByContributor = false),
            asset(3, taken = at, archived = true),
            asset(4, taken = at, trashedAt = "2024-06-02T00:00:00Z"),
            asset(5, taken = null, createdAt = "2024-05-16T12:00:00Z"),
            asset(6, taken = at, library = SHARED, contributor = BEN),
            asset(7, taken = "2024-05-15T12:00:00", library = SHARED, contributor = BEN),
            asset(8, taken = at, library = SHARED, contributor = id(0xac)),
        )
        tell(trip(parts = listOf(part(), part(from = "2024-05-16T00:00:00", contributor = BEN))))

        assertEquals(ids(6, 1), shown())
        assertEquals(ids(1), shown(scope = Scope.PERSONAL))
        assertEquals(ids(6), shown(scope = Scope.SHARED))
        assertEquals(listOf(2, 1, 1), Scope.entries.map { trips(it).single().count })
    }

    @Test
    fun `a trip of which the scope shows nothing is not listed`() {
        apply(asset(1, taken = "2024-05-16T12:00:00"))
        tell(trip(Alps, listOf(part("2024-07-01T00:00:00", "2024-07-02T00:00:00"))), trip())

        assertEquals(listOf(Nice), trips().map { it.id })
        assertEquals(emptyList<Trip>(), trips(Scope.SHARED))
    }

    @Test
    fun `what the user hides is in no trip, and one of nothing else is not listed`() {
        apply(asset(1, taken = "2024-05-15T12:00:00"), asset(2, taken = "2024-05-16T12:00:00"))
        tell(trip())

        hide(2)
        assertEquals(ids(1), shown())
        assertEquals(1 to key(1), trips().single().run { count to cover.key })

        hide(1)
        assertEquals(emptyList<Trip>(), trips())
    }

    @Test
    fun `a stack counts once and shows its key photo if that was taken on the trip`() {
        apply(
            asset(1, taken = "2024-05-16T12:00:00", stack = 0x60),
            asset(2, taken = "2024-05-16T12:00:01", stack = 0x60),
            asset(3, taken = "2024-05-17T17:00:00", stack = 0x61),
            asset(4, taken = "2024-05-17T19:00:00", stack = 0x61),
            stacks = listOf(stack(0x60, keyAsset = 2), stack(0x61, keyAsset = 4)),
        )
        tell(trip())

        assertEquals(ids(3, 2), shown())
        assertEquals(2, trips().single().count)
    }

    @Test
    fun `a photo in both libraries counts once`() {
        val at = "2024-05-16T12:00:00"
        apply(
            asset(1, taken = at, sha256 = "a".repeat(64)),
            asset(2, taken = at, library = SHARED, sha256 = "a".repeat(64)),
        )
        tell(trip())
        assertEquals(1, trips().single().count)
        assertEquals(1, trips(Scope.PERSONAL).single().count)
    }

    @Test
    fun `the same trips are no news, and those of today replace those of yesterday`() {
        apply(asset(1, taken = "2024-05-16T12:00:00"), asset(2, taken = "2024-07-01T12:00:00"))
        assertTrue(tell(trip()))
        assertFalse(tell(trip()))
        assertTrue(tell(trip(parts = listOf(part("2024-07-01T00:00:00", "2024-07-02T00:00:00")))))
        assertEquals(ids(2), shown())
        assertTrue(tell())
        assertEquals(emptyList<String>(), shown())
    }

    @Test
    fun `every kind of destination is read, and one only a later app knows is left out`() {
        apply(asset(1, taken = "2024-05-16T12:00:00"))
        for ((told, expected) in listOf(
            """{"kind":"city","name":"Bern"}""" to Destination.City("Bern"),
            """{"kind":"region","name":"Tuscany","de":"Toskana"}""" to Destination.Region("Tuscany", "Toskana"),
            """{"kind":"countries","countryCodes":["AT","SI"]}""" to Destination.Countries(listOf("AT", "SI")),
            """{"kind":"planet","name":"Mars"}""" to null,
            null to null,
        )) {
            tell(trip(destination = told))
            assertEquals("$told", expected, trips().single().destination)
        }
    }

    @Test
    fun `changes show at once, also over what the server tells meanwhile, and go out one by one`() {
        apply(asset(1, taken = "2024-05-16T12:00:00"))
        tell(trip())
        assertTrue(changes.enqueue(TripChange.Rename(Nice, "By the sea")))
        assertTrue(changes.enqueue(TripChange.Hide(Nice, hidden = true)))
        tell(trip(name = "Elsewhere"))
        assertEquals("By the sea" to true, trips().single().run { name to isHidden })
        assertTrue(changes.enqueue(TripChange.Rename(Nice, null)))
        assertTrue(changes.enqueue(TripChange.Hide(Nice, hidden = false)))
        assertEquals(null to false, trips().single().run { name to isHidden })

        assertEquals(json("""{"type":"renameTrip","tripId":"$Nice","name":"By the sea"}"""), sent())
        assertEquals(json("""{"type":"setTripHidden","tripId":"$Nice","hidden":true}"""), sent())
        assertEquals(json("""{"type":"renameTrip","tripId":"$Nice"}"""), sent())
        assertEquals(json("""{"type":"setTripHidden","tripId":"$Nice","hidden":false}"""), sent())
        assertNull(changes.next())
    }

    @Test
    fun `a change is about its trip alone`() {
        apply(asset(1, taken = "2024-05-16T12:00:00"), asset(2, taken = "2024-07-01T12:00:00"))
        tell(trip(Alps, listOf(part("2024-07-01T00:00:00", "2024-07-02T00:00:00"))), trip())
        changes.enqueue(TripChange.Rename(Nice, "By the sea"))
        assertEquals(listOf(null, "By the sea"), trips().map { it.name })
    }

    @Test
    fun `what changes nothing is not queued`() {
        apply(asset(1, taken = "2024-05-16T12:00:00"))
        tell(trip(name = "By the sea"))
        for (change in listOf(
            TripChange.Rename(Nice, "By the sea"),
            TripChange.Hide(Nice, hidden = false),
            TripChange.Rename(Alps, "Gone"),
            TripChange.Hide(Alps, hidden = true),
        )) {
            assertFalse("$change", changes.enqueue(change))
        }
        assertEquals(0, changes.waiting())
    }

    @Test
    fun `a refused change is undone and told`() {
        apply(asset(1, taken = "2024-05-16T12:00:00"))
        tell(trip())
        changes.enqueue(TripChange.Rename(Nice, "By the sea"))
        assertEquals("trip_not_found", changes.refused(checkNotNull(changes.next()), "trip_not_found")?.code)
        assertNull(trips().single().name)
    }

    @Test
    fun `a trip is looked for in its time and not in the whole library`() {
        val plan =
            database.look { connection ->
                connection.query("EXPLAIN QUERY PLAN ${tripSummary(Scope.ALL)}") { it.getText(3) }
            }
        assertEquals(
            "$plan",
            emptyList<String>(),
            plan.filter { it.startsWith("SCAN a") || it.startsWith("SCAN assets") },
        )
        assertTrue("$plan", plan.any { "SEARCH a USING INDEX assets_by_time (taken_at>? AND taken_at<?)" in it })
    }
}

private val LENIENT = Json { ignoreUnknownKeys = true }
