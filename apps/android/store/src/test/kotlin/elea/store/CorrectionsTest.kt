package elea.store

import elea.core.ApiClient
import elea.core.ApiException
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import mockwebserver3.Dispatcher
import mockwebserver3.MockResponse
import mockwebserver3.MockWebServer
import mockwebserver3.RecordedRequest
import okhttp3.OkHttpClient
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.YearMonth
import java.time.ZoneOffset
import java.util.concurrent.CopyOnWriteArrayList
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

private fun at(text: String) = LocalDateTime.parse(text).toInstant(ZoneOffset.UTC).toEpochMilli()

private const val HOUR = 3600L

/** Corrections in the queue, as the store shows them and against what the server says meanwhile. */
class CorrectionsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var mirror: Mirror
    private lateinit var changes: Changes

    private val basel = KnownPlace(7, Place("Basel", "Basel-City", "CH"), Coordinates(47.55839, 7.57327))

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        mirror = Mirror(database)
        changes = Changes(database)
    }

    @After
    fun close() = database.close()

    private fun restart() {
        close()
        open()
    }

    private fun sync(
        vararg assets: String,
        number: Long = changes.beginSync(),
    ) = mirror.apply(parsed(page(assets = assets.toList())), number)

    private fun keys(vararg numbers: Int) =
        database.look { connection ->
            numbers
                .map { number ->
                    connection.query("SELECT key FROM assets WHERE id = ?", id(number)) { it.getLong(0) }.single()
                }.toLongArray()
        }

    private fun seen(number: Int) = checkNotNull(database.look { readAsset(it, keys(number).single()) })

    private fun moment(number: Int) = seen(number).let { Moment(it.takenAt, it.offsetSeconds) }

    private fun next() = checkNotNull(changes.next())

    private fun take() = next().also { changes.sent(it.id) }

    private fun putAside() = database.look { it.query("SELECT asset_id FROM uncorrected") { row -> row.getText(0) } }

    private fun timeline() = database.scan { readTimeline(it, TimelineView.LIBRARY) }

    private fun set(
        local: String,
        offset: Int? = null,
    ) = Correction.SetTime(LocalDateTime.parse(local), offset)

    @Test
    fun `one time for all shows at once and goes out to the nanosecond`() {
        sync(asset(1), asset(2, taken = null), asset(3))

        assertNotNull(changes.enqueue(set("2001-02-03T04:05:06.123456789", -19800), keys(1, 2)))

        val moment = Moment(at("2001-02-03T04:05:06.123"), -19800)
        assertEquals(listOf(moment, moment), listOf(moment(1), moment(2)))
        assertEquals(CaptureSource.OFFSET, seen(2).source)
        assertEquals(listOf(true, false), listOf(seen(1).isTimeQueued, seen(3).isTimeQueued))
        assertEquals(
            """{"type":"setCaptureTime","local":"2001-02-03T04:05:06.123456789","offsetSeconds":-19800,""" +
                """"assetIds":["${id(1)}","${id(2)}"]}""",
            next().command().toString(),
        )
    }

    @Test
    fun `without an offset it is only the wall clock that is known`() {
        sync(asset(1))
        changes.enqueue(set("2001-02-03T04:05"), keys(1))
        assertEquals(Moment(at("2001-02-03T04:05"), null) to CaptureSource.LOCAL, moment(1) to seen(1).source)
        assertEquals(
            """{"type":"setCaptureTime","local":"2001-02-03T04:05:00.000000000","offsetSeconds":null,""" +
                """"assetIds":["${id(1)}"]}""",
            next().command().toString(),
        )
    }

    @Test
    fun `a shift keeps distances, fractions and offsets, also over the end of a year and a clock change`() {
        sync(
            asset(1, taken = "2023-12-31T23:30:00.250"),
            asset(2, taken = "2024-03-31T01:30:00"),
            asset(3, taken = null),
        )

        changes.enqueue(Correction.ShiftTime(HOUR), keys(1, 2, 3))

        assertEquals(Moment(at("2024-01-01T00:30:00.250"), 7200), moment(1))
        // An hour that no clock in Berlin showed: the wall clock is moved, whatever the zone may do.
        assertEquals(Moment(at("2024-03-31T02:30:00"), 7200), moment(2))
        assertNull("without a time there is nothing to shift", seen(3).source)
        assertEquals(listOf(id(1), id(2)), next().assetIds)
        assertEquals(
            """{"type":"shiftCaptureTime","seconds":3600,"assetIds":["${id(1)}","${id(2)}"]}""",
            next().command().toString(),
        )
    }

    @Test
    fun `another offset leaves the wall clock and what has no time`() {
        sync(asset(1), asset(2, taken = null))
        assertNull("it has that already", changes.enqueue(Correction.SetOffset(7200), keys(1)))
        changes.enqueue(Correction.SetOffset(32400), keys(1, 2))
        assertEquals(Moment(at("2024-05-01T12:00:00"), 32400), moment(1))
        assertEquals(
            """{"type":"setCaptureOffset","offsetSeconds":32400,"assetIds":["${id(1)}"]}""",
            next().command().toString(),
        )
    }

    @Test
    fun `takes times from 1800 to tomorrow, and all or none`() {
        val now = at("2024-06-01T10:00:00")
        sync(asset(1, taken = "1800-01-01T00:00:00"), asset(2, taken = "2024-06-02T10:00:00"))

        fun refusal(correction: Correction) =
            assertThrows(Impossible::class.java) { changes.enqueue(correction, keys(1, 2), now) }.code

        assertEquals("invalid_capture_time", refusal(Correction.ShiftTime(1)))
        assertEquals("invalid_capture_time", refusal(Correction.ShiftTime(-1)))
        assertEquals("invalid_capture_time", refusal(Correction.ShiftTime(99_999L * 24 * HOUR)))
        assertEquals("invalid_capture_time", refusal(set("1799-12-31T23:59:59")))
        assertEquals("invalid_capture_time", refusal(set("2024-06-02T10:00:01")))
        assertNull(changes.next())
        assertEquals(at("1800-01-01T00:00:00"), seen(1).takenAt)

        assertNotNull(changes.enqueue(set("2024-06-02T10:00:00"), keys(1), now))
        assertNotNull(changes.enqueue(set("1800-01-01T00:00:00"), keys(2), now))
    }

    @Test
    fun `a wrong year in the file does not keep its offset from being changed`() {
        sync(asset(1, taken = "2099-01-01T00:00:00"))
        assertNotNull(changes.enqueue(Correction.SetOffset(HOUR.toInt()), keys(1)))
        assertEquals(Moment(at("2099-01-01T00:00:00"), HOUR.toInt()), moment(1))
        assertThrows(Impossible::class.java) { changes.enqueue(Correction.ShiftTime(HOUR), keys(1)) }
    }

    @Test
    fun `leaves out what is so already, in the trash or gone`() {
        sync(asset(1), asset(2, trashedAt = "2024-06-02T00:00:00Z"), asset(3))
        val key = keys(3)
        sync(asset(1))
        mirror.apply(parsed(page(tombstones = listOf(gone("asset", id(3))))), changes.beginSync())

        assertNull(changes.enqueue(set("2024-05-01T12:00:00", 7200), keys(1)))
        assertNull(changes.enqueue(Correction.RemoveLocation, keys(2) + key))
        assertNull(changes.enqueue(Correction.ShiftTime(0), keys(1)))
        assertNull(changes.next())
    }

    @Test
    fun `corrections add up in the order they were made and come off one by one`() {
        sync(asset(1))
        changes.enqueue(Correction.ShiftTime(HOUR), keys(1))
        changes.enqueue(Correction.SetOffset(0), keys(1))
        changes.enqueue(Correction.ShiftTime(-3 * HOUR), keys(1))
        assertEquals(Moment(at("2024-05-01T10:00:00"), 0), moment(1))

        assertEquals("no_capture_time", changes.refused(next(), "no_capture_time")?.code)
        assertEquals("the others keep their effect", Moment(at("2024-05-01T09:00:00"), 0), moment(1))

        val under = changes.beginSync()
        take()
        sync(asset(1, taken = "2024-05-01T20:00:00"), number = under)
        assertEquals("on top of what someone else said", Moment(at("2024-05-01T17:00:00"), 0), moment(1))

        changes.refused(next(), "asset_trashed")
        assertEquals(Moment(at("2024-05-01T20:00:00"), 0), moment(1))
        sync(asset(1, taken = "2024-05-01T21:00:00"))
        assertEquals("nothing is left on top", Moment(at("2024-05-01T21:00:00"), 7200), moment(1))
        assertEquals(emptyList<String>(), putAside())
    }

    @Test
    fun `a correction goes to the others when one is gone, and is undone for them`() {
        sync(asset(1), asset(2))
        val undo = checkNotNull(changes.enqueue(Correction.ShiftTime(HOUR), keys(1, 2)))
        val shift = next()

        assertEquals(LeftOut(null, 1), changes.refused(shift, "assets_not_found", listOf(id(1)))?.leftOut)

        assertEquals(at("2024-05-01T12:00:00"), seen(1).takenAt)
        assertEquals(at("2024-05-01T13:00:00"), seen(2).takenAt)
        assertEquals(shift.commandId to listOf(id(2)), next().let { it.commandId to it.assetIds })
        changes.enqueue(undo)
        assertEquals(at("2024-05-01T12:00:00"), seen(2).takenAt)
    }

    @Test
    fun `what is queued outlasts the end of the app`() {
        sync(asset(1, city = "Bonn"))
        changes.enqueue(set("2001-02-03T04:05:06", 3600), keys(1))
        changes.enqueue(Correction.SetLocation(basel.position, basel), keys(1))
        restart()

        assertEquals(Moment(at("2001-02-03T04:05:06"), 3600), moment(1))
        sync(asset(1, city = "Bonn"))
        assertEquals("Basel", seen(1).place?.city)
        assertEquals("setCaptureTime", take().command()["type"]?.jsonPrimitive?.content)
        assertEquals(
            """{"type":"setLocation","latitude":47.55839,"longitude":7.57327,"assetIds":["${id(1)}"]}""",
            take().command().toString(),
        )
        restart()
        sync(asset(1, taken = "2001-02-03T04:05:06"))
        assertNull("the server has yet to name it", seen(1).place)
        assertNull(seen(1).queuedLocation)
    }

    @Test
    fun `the timeline, its months, the memories and the places follow`() {
        val day = LocalDate.of(2024, 5, 1)
        sync(
            asset(1, taken = "2023-07-10T12:00:00", city = "Bonn"),
            asset(2, taken = "2022-02-10T12:00:00", city = "Bonn"),
            asset(3, taken = null),
        )

        fun memories() = database.scan { readMemories(it, day, Scope.ALL) }.map { it.year }
        assertEquals(emptyList<Int>(), memories())

        changes.enqueue(set("2020-05-01T08:00:00"), keys(1))
        changes.enqueue(Correction.SetLocation(basel.position, basel), keys(1))
        changes.enqueue(set("2021-05-01T08:00:00"), keys(3))

        val timeline = timeline()
        assertEquals(keys(2, 3, 1).toList(), (0 until 3).map(timeline::key))
        assertEquals(
            listOf(YearMonth.of(2022, 2), YearMonth.of(2021, 5), YearMonth.of(2020, 5)),
            timeline.months.map { it.month },
        )
        assertEquals(listOf(CityName("Basel")), timeline.months.last().places)
        assertEquals(listOf(2021, 2020), memories())
        val places = database.scan { readPlaces(it, Scope.ALL) }
        assertEquals(listOf("Basel" to 47.55839, "Bonn" to 1.0), places.map { it.place.city to it.latitude })
        val inBasel = database.scan { readTimeline(it, TimelineView.LIBRARY, subject = Subject(place = basel.id)) }
        assertEquals(1, inBasel.size)
    }

    @Test
    fun `a place that was chosen goes by its German name at once, and one that is taken back again`() {
        val bonn = PlaceNames("Bundesstadt", "Rheinland")
        val german = PlaceNames("Baselstadt", null)
        sync(asset(1, city = "Bonn", german = bonn))
        val named = basel.copy(place = basel.place.copy(german = german))
        val undo = checkNotNull(changes.enqueue(Correction.SetLocation(basel.position, named), keys(1)))
        restart()
        assertEquals(german, seen(1).place?.german)
        assertEquals(
            CityName("Basel", "Baselstadt"),
            timeline()
                .months
                .single()
                .places
                .single(),
        )

        changes.enqueue(undo)
        assertEquals(Place("Bonn", "Region of Bonn", "DE", bonn), seen(1).place)
    }

    @Test
    fun `a pin has no name until the server gives it one, and a removed location none at all`() {
        sync(asset(1, city = "Bonn"), asset(2, city = "Bonn"))
        val pin = Coordinates(47.5, 7.5)
        changes.enqueue(Correction.SetLocation(pin), keys(1))
        changes.enqueue(Correction.RemoveLocation, keys(2))

        assertEquals(null to QueuedLocation.At(pin), seen(1).let { it.place to it.queuedLocation })
        assertEquals(null to QueuedLocation.None, seen(2).let { it.place to it.queuedLocation })
        assertEquals(emptyList<PlaceSummary>(), database.scan { readPlaces(it, Scope.ALL) })
        assertEquals("the time stays", Moment(at("2024-05-01T12:00:00"), 7200), moment(1))
        take()
        assertEquals("""{"type":"removeLocation","assetIds":["${id(2)}"]}""", next().command().toString())

        assertEquals("asset_trashed", changes.refused(next(), "asset_trashed")?.code)
        assertEquals("Bonn", seen(2).place?.city)
    }

    @Test
    fun `an undo takes back a correction the server does not have yet`() {
        sync(asset(1, city = "Bonn"), asset(2, taken = null))
        val time = checkNotNull(changes.enqueue(set("2001-02-03T04:05:06"), keys(1, 2)))
        val place = checkNotNull(changes.enqueue(Correction.RemoveLocation, keys(1)))
        assertEquals(2 to 1, time.count to place.count)

        changes.enqueue(place)
        changes.enqueue(time)

        assertEquals(Moment(at("2024-05-01T12:00:00"), 7200), moment(1))
        assertNull(seen(2).source)
        assertEquals("Bonn" to QueuedLocation.AsBefore, seen(1).let { it.place?.city to it.queuedLocation })
        val (first, second) = take() to take()
        assertEquals("""{"type":"undoCorrection","commandId":"${second.commandId}"}""", take().command().toString())
        assertEquals("""{"type":"undoCorrection","commandId":"${first.commandId}"}""", next().command().toString())
    }

    @Test
    fun `an undo shows at once also after the server took the correction, and after a restart`() {
        sync(asset(1, city = "Bonn"))
        val undo = checkNotNull(changes.enqueue(Correction.ShiftTime(HOUR), keys(1)))
        take()
        sync(asset(1, taken = "2024-05-01T13:00:00", city = "Bonn"))
        assertEquals(emptyList<String>(), putAside())

        changes.enqueue(undo)
        restart()
        assertEquals(Moment(at("2024-05-01T12:00:00"), 7200), moment(1))
        assertTrue(seen(1).isTimeQueued)

        sync(asset(1, taken = "2024-05-01T13:00:00", city = "Bonn"))
        assertEquals("what waits stays on top", at("2024-05-01T12:00:00"), seen(1).takenAt)
        assertEquals("correction_not_found", changes.refused(next(), "correction_not_found")?.code)
        assertEquals("too late", at("2024-05-01T13:00:00"), seen(1).takenAt)
    }

    @Test
    fun `an undo leaves alone what was corrected again since`() {
        sync(asset(1), asset(2))
        val undo = checkNotNull(changes.enqueue(Correction.ShiftTime(HOUR), keys(1, 2)))
        changes.enqueue(set("2001-02-03T04:05:06", 0), keys(1))

        changes.enqueue(undo)

        assertEquals(
            listOf(at("2001-02-03T04:05:06"), at("2024-05-01T12:00:00")),
            listOf(seen(1).takenAt, seen(2).takenAt),
        )
    }

    @Test
    fun `a refused correction takes its undo along and tells nobody who took it back`() {
        sync(asset(1))
        val undo = checkNotNull(changes.enqueue(Correction.ShiftTime(HOUR), keys(1)))
        changes.enqueue(undo)

        assertNull(changes.refused(next(), "assets_not_found"))

        assertNull(changes.next())
        assertEquals(Moment(at("2024-05-01T12:00:00"), 7200), moment(1))
        assertFalse(seen(1).isTimeQueued)
    }

    @Test
    fun `several thousand go out in commands the server takes, and come back in as many`() {
        val numbers = (1..2500).toList().toIntArray()
        sync(*numbers.map { asset(it) }.toTypedArray())
        val undo = checkNotNull(changes.enqueue(Correction.ShiftTime(HOUR), keys(*numbers)))

        assertEquals(2500, undo.count)
        assertEquals(
            setOf(at("2024-05-01T13:00:00")),
            timeline().let { all -> (0 until 2500).map(all::takenAt) }.toSet(),
        )
        assertEquals(listOf(1000, 1000, 500), List(3) { take().assetIds.size })
        changes.enqueue(undo)
        assertEquals(
            setOf(at("2024-05-01T12:00:00")),
            timeline().let { all -> (0 until 2500).map(all::takenAt) }.toSet(),
        )
        assertEquals(listOf(Field.CAPTURE_UNDO), List(3) { take().field }.distinct())
        assertNull(changes.next())
    }

    @Test
    fun `an asset that is gone takes what was put aside along, and comes back corrected`() {
        sync(asset(1))
        changes.enqueue(Correction.ShiftTime(HOUR), keys(1))
        mirror.apply(parsed(page(tombstones = listOf(gone("asset", id(1))))), changes.beginSync())
        assertEquals(emptyList<String>(), putAside())
        mirror.beginResync()
        sync(asset(1, taken = "2024-05-01T15:00:00"))
        assertEquals(at("2024-05-01T16:00:00"), seen(1).takenAt)
    }
}

/** Corrections between the library and a server. */
class LibraryCorrectionsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val cache by lazy { folder.newFolder() }
    private val server = MockWebServer()

    @Volatile
    private var sync: () -> String = { page() }

    /** Answers a command. */
    @Volatile
    private var takes: (JsonObject) -> MockResponse = { answer("""{"id":"${id(1)}","seq":1}""") }

    /** Answers anything else, by its path. */
    @Volatile
    private var answers: (RecordedRequest) -> MockResponse = { refusal(404, "not_found") }
    private val commands = CopyOnWriteArrayList<JsonObject>()

    @Before
    fun start() {
        server.dispatcher =
            object : Dispatcher() {
                override fun dispatch(request: RecordedRequest): MockResponse =
                    when (request.url.encodedPath) {
                        "/api/sync" -> {
                            answer(sync())
                        }

                        "/api/commands" -> {
                            val body = Json.parseToJsonElement(checkNotNull(request.body).utf8()).jsonObject
                            commands += body
                            takes(body.getValue("command").jsonObject)
                        }

                        else -> {
                            answers(request)
                        }
                    }
            }
        server.startOnLoopback()
    }

    @After
    fun stop() = server.close()

    private fun answer(body: String) = MockResponse.Builder().body(body).build()

    private fun refusal(
        status: Int,
        code: String,
        vararg assets: Int,
    ) = MockResponse
        .Builder()
        .code(status)
        .body("""{"error":"$code","message":"","assetIds":[${assets.joinToString { "\"${id(it)}\"" }}]}""")
        .build()

    private fun test(block: suspend (Library) -> Unit) =
        runBlocking {
            val api = ApiClient(OkHttpClient(), server.url("/"), "secret")
            Library.open(folder.root, cache, ME, api, WritingPainter).use { withTimeout(20.seconds) { block(it) } }
        }

    private suspend fun Library.sync(vararg assets: String) {
        sync = { page(assets = assets.toList()) }
        refresh()
        sync = { page() }
    }

    private suspend fun Library.key(index: Int) = timeline(TimelineView.LIBRARY).first().key(index)

    private suspend fun Library.takenAt() = checkNotNull(asset(key(0)).first()).takenAt

    private fun typeOf(command: JsonObject) =
        command
            .getValue("command")
            .jsonObject
            .getValue("type")
            .jsonPrimitive.content

    @Test
    fun `an undo after the server took it names the command it was`() =
        test { library ->
            library.sync(asset(1))
            sync = { page(assets = listOf(asset(1, taken = "2024-05-01T13:00:00"))) }
            val undo = checkNotNull(library.correct(Correction.ShiftTime(HOUR), longArrayOf(library.key(0))))
            library.status.first { it.waiting == 0 }
            library.refresh()

            sync = { page(assets = listOf(asset(1))) }
            assertTrue(library.undo(undo))
            assertEquals(at("2024-05-01T12:00:00"), library.takenAt())
            library.status.first { it.waiting == 0 }
            library.refresh()

            assertEquals(at("2024-05-01T12:00:00"), library.takenAt())
            assertEquals(listOf("shiftCaptureTime", "undoCorrection"), commands.map(::typeOf))
            assertEquals(
                commands[0]["id"],
                commands[1].getValue("command").jsonObject["commandId"],
            )
        }

    @Test
    fun `a refused correction is told and taken back`() =
        test { library ->
            library.sync(asset(1))
            takes = { refusal(409, "asset_trashed") }
            library.correct(Correction.ShiftTime(HOUR), longArrayOf(library.key(0)))
            assertEquals("asset_trashed", library.refused.first().code)
            assertEquals(at("2024-05-01T12:00:00"), library.takenAt())
            assertNull(library.correct(Correction.ShiftTime(-10_000_000_000), longArrayOf(library.key(0))))
            assertEquals("invalid_capture_time", library.refused.first().code)
        }

    @Test
    fun `going back to the files is up to the server and can be undone`() =
        test { library ->
            library.sync(asset(1, taken = "2024-05-01T13:00:00"))
            sync = { page(assets = listOf(asset(1))) }

            val outcome = library.resetTimes(longArrayOf(library.key(0)))

            assertNull(outcome.failure)
            assertEquals(at("2024-05-01T12:00:00"), library.takenAt())
            sync = { page(assets = listOf(asset(1, taken = "2024-05-01T13:00:00"))) }
            library.undo(checkNotNull(outcome.undo))
            assertEquals(at("2024-05-01T13:00:00"), library.takenAt())
            library.status.first { it.waiting == 0 }
            assertEquals(listOf("resetCaptureTime", "undoCorrection"), commands.map(::typeOf))
        }

    @Test
    fun `without the server nothing goes back, and of many only those it took`() =
        test { library ->
            library.sync(*(1..1200).map { asset(it) }.toTypedArray())
            val timeline = library.timeline(TimelineView.LIBRARY).first()
            val keys = LongArray(timeline.size, timeline::key)
            takes = { if (commands.size > 1) refusal(500, "internal") else answer("""{"id":"${id(1)}","seq":1}""") }

            val partly = library.resetLocations(keys)
            assertEquals(1000, partly.undo?.count)
            assertEquals("internal", (partly.failure as ApiException.Refused).code)
            val sizes =
                commands.map {
                    it
                        .getValue("command")
                        .jsonObject
                        .getValue("assetIds")
                        .jsonArray.size
                }
            assertEquals(listOf(1000, 200), sizes)

            server.close()
            val nothing = library.resetTimes(keys)
            assertNull(nothing.undo)
            assertTrue(nothing.failure is ApiException.Unreachable)
        }

    @Test
    fun `goes back to the files for the others when some are gone or in the trash`() =
        test { library ->
            library.sync(*(1..1003).map { asset(it) }.toTypedArray())
            val timeline = library.timeline(TimelineView.LIBRARY).first()
            val keys = LongArray(timeline.size, timeline::key)
            takes = { command ->
                val asked = command.getValue("assetIds").jsonArray.map { it.jsonPrimitive.content }
                when {
                    id(1) in asked -> refusal(404, "assets_not_found", 1)
                    id(2) in asked -> refusal(409, "asset_trashed", 2)
                    else -> answer("""{"id":"${id(1)}","seq":1}""")
                }
            }

            val outcome = library.resetTimes(keys)

            assertNull(outcome.failure)
            assertEquals(1001, outcome.undo?.count)
            val told = listOf(library.refused.first(), library.refused.first())
            assertEquals(
                listOf("assets_not_found" to LeftOut(null, 1), "asset_trashed" to LeftOut(null, 1)),
                told.map { it.code to it.leftOut },
            )
        }

    @Test
    fun `says why nothing goes back to the files, unless all of it is gone`() =
        test { library ->
            library.sync(asset(1))
            takes = { refusal(409, "asset_trashed", 1) }
            val trashed = library.resetLocations(longArrayOf(library.key(0)))
            assertNull(trashed.undo)
            assertEquals("asset_trashed", (trashed.failure as ApiException.Refused).code)

            takes = { refusal(404, "assets_not_found", 1) }
            val gone = library.resetLocations(longArrayOf(library.key(0)))
            assertEquals(null to null, gone.undo to gone.failure)
            assertNull(withTimeoutOrNull(100.milliseconds) { library.refused.first() })
            assertEquals(2, commands.size)
        }

    @Test
    fun `asks the server for places and for what the file says`() =
        test { library ->
            library.sync(asset(1))
            answers = { request ->
                if (request.url.encodedPath == "/api/places/search" && request.url.queryParameter("name") == "bas") {
                    answer(
                        """
                        [{"id":7,"city":"Basel","countryCode":"CH","latitude":47.5,"longitude":7.5},
                         {"id":8,"city":"Bastia","region":"Corsica","countryCode":"FR","latitude":42.5,"longitude":9.5,
                          "de":{"city":"Bastia","region":"Korsika"}}]
                        """,
                    )
                } else if (request.url.encodedPath == "/api/assets/${id(1)}") {
                    answer(
                        """
                        {"capture":{"local":"2024-05-01T13:00:00.123456789","offsetSeconds":7200,"source":"offset"},
                         "captureCorrection":{"original":{"local":"2024-05-01T12:00:00.000000000","source":"local"}},
                         "location":null,"locationCorrection":{"original":null}}
                        """,
                    )
                } else {
                    refusal(404, "not_found")
                }
            }

            val basel = KnownPlace(7, Place("Basel", null, "CH"), Coordinates(47.5, 7.5))
            val corsica = Place("Bastia", "Corsica", "FR", PlaceNames("Bastia", "Korsika"))
            assertEquals(
                listOf(basel, KnownPlace(8, corsica, Coordinates(42.5, 9.5))),
                library.placesNamed("bas"),
            )
            val metadata = checkNotNull(library.metadata(library.key(0)))
            assertEquals(LocalDateTime.parse("2024-05-01T13:00:00.123456789"), metadata.capture?.local)
            val original = metadata.captureCorrection?.original
            assertEquals(Moment(at("2024-05-01T12:00:00"), null), original?.moment)
            assertEquals(Corrected<Coordinates>(null), metadata.locationCorrection)
        }

    @Test
    fun `tells when something was taken, without what is in the trash`() =
        test { library ->
            library.sync(asset(1), asset(2, taken = null), asset(3, trashedAt = "2024-06-02T00:00:00Z"))
            val timeline = library.timeline(TimelineView.LIBRARY).first()
            val trash = library.timeline(TimelineView.TRASH).first()
            val keys = LongArray(2, timeline::key) + trash.key(0)
            assertEquals(
                setOf(null, Moment(at("2024-05-01T12:00:00"), 7200)),
                library.moments(keys).toSet(),
            )
            assertEquals(2, library.moments(keys).size)
        }
}
