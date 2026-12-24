package elea.store

import elea.media.CAMERA_FOLDER
import elea.media.Clock
import elea.media.FakePhone
import elea.media.FileHash
import elea.media.MediaKind
import elea.media.hashed
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.ZoneOffset

class MemoriesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val today = LocalDate.of(2026, 12, 23)
    private val clock = Clock()
    private val media = FakePhone(clock)
    private lateinit var database: Database
    private lateinit var phone: Phone

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
        phone = Phone(database, MutableStateFlow(0L), {}, clock) { ZoneId.of("America/New_York") }
        apply()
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

    private fun at(text: String) = LocalDateTime.parse(text).toInstant(ZoneOffset.UTC).toEpochMilli()

    private fun onPhone(
        name: String,
        taken: String,
        clip: Boolean = false,
    ) = media.add(name, taken = at(taken), kind = if (clip) MediaKind.VIDEO else MediaKind.PHOTO)

    private fun scanPhone() = runBlocking { phone.update(media, setOf(CAMERA_FOLDER)) }

    private fun memories(
        day: LocalDate = today,
        scope: Scope = Scope.ALL,
    ) = database.scan { readMemories(it, day, scope) }

    private fun years(
        day: LocalDate = today,
        scope: Scope = Scope.ALL,
    ) = memories(day, scope).map { it.year to it.count }

    /** What the memory in [year] shows, as ids of assets and names of files. */
    private fun shown(
        year: Int,
        day: LocalDate = today,
        scope: Scope = Scope.ALL,
    ): List<String> {
        val timeline = database.scan { readMemory(it, day, year, scope) }
        return (0 until timeline.size).map { name(timeline.key(it)) }
    }

    private fun name(key: Long) =
        database.look { connection ->
            connection
                .query(
                    """
                    SELECT id FROM assets WHERE key = ?1
                    UNION ALL SELECT name FROM phone_files WHERE key = ?1 AND asset_key IS NULL
                    """,
                    key,
                ) { it.getText(0) }
                .single()
        }

    private fun cover(year: Int) = memories().single { it.year == year }.cover.map { name(it.key) }

    @Test
    fun `an empty library has no memories`() {
        assertEquals(emptyList<Memory>(), memories())
        assertEquals(emptyList<String>(), shown(2025))
    }

    @Test
    fun `each earlier year has the day from midnight to midnight, the latest year first`() {
        apply(
            asset(1, taken = "2025-12-23T00:00:00"),
            asset(2, taken = "2025-12-23T23:59:59.999"),
            asset(3, taken = "2025-12-22T23:59:59.999"),
            asset(4, taken = "2025-12-24T00:00:00"),
            asset(5, taken = "2023-12-23T12:00:00"),
            asset(6, taken = "1969-12-23T12:00:00"),
            asset(7, taken = "2023-11-23T12:00:00"),
        )
        assertEquals(listOf(2025 to 2, 2023 to 1, 1969 to 1), years())
        assertEquals(listOf(id(2), id(1)), shown(2025))
        assertEquals(LocalDate.of(1969, 12, 23), memories().last().firstDay)
        assertEquals("a year without one", emptyList<String>(), shown(2024))
    }

    @Test
    fun `the year itself and those after it are no memories`() {
        apply(asset(1, taken = "2026-12-23T08:00:00"), asset(2, taken = "2027-12-23T08:00:00"))
        assertEquals(emptyList<Any>(), years())
    }

    @Test
    fun `the first and the last day of the year stay in their year`() {
        apply(asset(1, taken = "2024-12-31T23:59:59"), asset(2, taken = "2025-01-01T00:00:00"))
        assertEquals(listOf(2024 to 1), years(LocalDate.of(2026, 12, 31)))
        assertEquals(listOf(2025 to 1), years(LocalDate.of(2026, 1, 1)))
    }

    @Test
    fun `a common year remembers 29 February with the 28th, a leap year each on its own`() {
        apply(
            asset(1, taken = "2024-02-28T12:00:00"),
            asset(2, taken = "2024-02-29T23:59:59"),
            asset(3, taken = "2024-03-01T00:00:00"),
            asset(4, taken = "2023-02-28T12:00:00"),
            asset(5, taken = "2023-03-01T12:00:00"),
        )
        val common = memories(LocalDate.of(2026, 2, 28))
        assertEquals(listOf(2024 to 2, 2023 to 1), common.map { it.year to it.count })
        assertEquals(
            LocalDate.of(2024, 2, 28) to LocalDate.of(2024, 2, 29),
            common[0].firstDay to common[0].lastDay,
        )
        assertEquals(listOf(id(2), id(1)), shown(2024, LocalDate.of(2026, 2, 28)))
        assertEquals(listOf(2024 to 1, 2023 to 1), years(LocalDate.of(2026, 3, 1)))

        assertEquals(listOf(2024 to 1, 2023 to 1), years(LocalDate.of(2028, 2, 28)))
        assertEquals(listOf(id(1)), shown(2024, LocalDate.of(2028, 2, 28)))
        assertEquals(listOf(2024 to 1), years(LocalDate.of(2028, 2, 29)))
        assertEquals(listOf(id(2)), shown(2024, LocalDate.of(2028, 2, 29)))
        assertEquals(emptyList<String>(), shown(2023, LocalDate.of(2028, 2, 29)))
        assertEquals("1900 was no leap year", 1, memorySpan(LocalDate.of(2026, 2, 28), 1900).days())
    }

    private fun LongRange.days() = (last - first + 1) / (24 * 60 * 60 * 1000L)

    @Test
    fun `holds what the library shows`() {
        val day = "2025-12-23T12:00:00"
        apply(
            asset(1, taken = day, archived = true),
            asset(2, taken = day, trashedAt = "2026-06-02T00:00:00Z"),
            asset(3, taken = null, createdAt = "2025-12-23T12:00:00Z"),
            asset(4, taken = day),
        )
        assertEquals(listOf(2025 to 1), years())
        assertEquals(listOf(id(4)), shown(2025))
        apply(asset(4, taken = day, archived = true))
        assertEquals("a year of which nothing is shown", emptyList<Any>(), years())
    }

    @Test
    fun `photos of a stack count as the timeline shows them`() {
        apply(
            asset(1, taken = "2025-12-23T12:00:00", stack = 9),
            asset(2, taken = "2025-12-23T12:00:01", stack = 9),
            stacks = listOf(stack(9, keyAsset = 1)),
        )
        val timeline = database.scan { readTimeline(it, TimelineView.LIBRARY) }
        assertEquals(listOf(2025 to timeline.size), years())
    }

    @Test
    fun `holds what is in the scope, a photo in both libraries once`() {
        val file = "ab".repeat(32)
        val day = "2025-12-23T12:00:00"
        apply(
            asset(1, taken = day, sha256 = file),
            asset(2, taken = day, sha256 = file, library = SHARED),
            asset(3, taken = day),
            asset(4, taken = "2024-12-23T12:00:00", library = SHARED, contributor = BEN),
        )
        assertEquals(listOf(2025 to 2, 2024 to 1), years())
        assertEquals(listOf(2025 to 2), years(scope = Scope.PERSONAL))
        assertEquals(listOf(2025 to 1, 2024 to 1), years(scope = Scope.SHARED))
        assertEquals(listOf(id(3), id(2)), shown(2025))
        assertEquals(listOf(id(3), id(1)), shown(2025, scope = Scope.PERSONAL))
        assertEquals(listOf(id(2)), shown(2025, scope = Scope.SHARED))
    }

    @Test
    fun `the cover is up to three, favourites first, then the newest`() {
        apply(
            asset(1, taken = "2025-12-23T09:00:00", favourite = true),
            asset(2, taken = "2025-12-23T10:00:00", thumbhash = null),
            asset(3, taken = "2025-12-23T11:00:00", thumbhash = "AQID"),
            asset(4, taken = "2025-12-23T12:00:00"),
            asset(5, taken = "2024-12-23T12:00:00"),
        )
        assertEquals(listOf(id(1), id(4), id(3)), cover(2025))
        assertEquals(versionOf(byteArrayOf(1, 2, 3)), memories()[0].cover[2].version)
        assertEquals(listOf(id(5)), cover(2024))
    }

    @Test
    fun `what is only on the phone belongs to it by the wall clock`() {
        apply(asset(1, taken = "2025-12-23T12:00:00"))
        onPhone("late.jpg", "2025-12-23T23:59:59")
        onPhone("next.jpg", "2025-12-24T00:00:00")
        onPhone("clip.mp4", "2025-12-23T00:00:00", clip = true)
        onPhone("old.jpg", "2019-12-23T08:00:00")
        scanPhone()

        assertEquals(listOf(2025 to 3, 2019 to 1), years())
        assertEquals(listOf("late.jpg", id(1), "clip.mp4"), shown(2025))
        assertEquals(listOf("late.jpg", id(1), "clip.mp4"), cover(2025))
        assertEquals(listOf(2025 to 3, 2019 to 1), years(scope = Scope.PERSONAL))
        assertEquals("nothing shared is only on the phone", emptyList<Any>(), years(scope = Scope.SHARED))
    }

    @Test
    fun `a photo of the phone that the server has is there once, with the key it had`() {
        val key = onPhone("new.jpg", "2025-12-23T12:00:00")
        scanPhone()
        val before = memories().single().cover.single()
        assertNull(before.thumbhash)

        val sha256 = "new.jpg".byteInputStream().hashed { }.sha256
        val seconds = media.modifiedSeconds(key)
        runBlocking { phone.learn(listOf(FileHash(key, "new.jpg".length.toLong(), seconds, sha256, seconds * 1000))) }
        val file = resource(0x1001, sha256 = sha256, size = "new.jpg".length)
        apply(asset(1, taken = "2025-12-23T12:00:00", resources = listOf(file)))

        val after = memories().single()
        assertEquals(1, after.count)
        assertEquals(before.key, after.cover.single().key)
        assertNotEquals("the image comes from the server now", before, after.cover.single())
    }

    @Test
    fun `an edit on the phone changes the cover`() {
        val key = onPhone("edited.jpg", "2025-12-23T12:00:00")
        scanPhone()
        val before = memories()
        clock.millis += 60_000
        media.change(key, bytes = "edited again".encodeToByteArray(), modifiedSeconds = clock.millis / 1000)
        scanPhone()

        assertEquals(before.map { it.cover[0].key }, memories().map { it.cover[0].key })
        assertNotEquals(before, memories())
    }

    @Test
    fun `an opened memory names its places`() {
        apply(
            asset(1, taken = "2025-12-23T12:00:00", city = "Bonn"),
            asset(2, taken = "2025-12-24T12:00:00", city = "Köln"),
        )
        val months = database.scan { readMemory(it, today, 2025, Scope.ALL) }.months
        assertEquals(listOf(listOf(CityName("Bonn"))), months.map { it.places })
    }

    @Test
    fun `reads only the day from the indexes of the timeline`() {
        for (scope in Scope.entries) {
            val assets = plan(memoryAssets(scope), " a ")
            assertEquals(
                listOf(
                    "SEARCH a USING INDEX assets_by_stack (stack_id=?)",
                    "SEARCH a USING INDEX assets_by_time (taken_at>? AND taken_at<?)",
                ),
                assets,
            )
        }
        val files = plan(MEMORY_FILES, " f ")
        assertEquals(listOf("SEARCH f USING INDEX phone_files_by_time (taken_at>? AND taken_at<?)"), files)
    }

    private fun plan(
        sql: String,
        table: String,
    ) = database.look { connection ->
        connection.query("EXPLAIN QUERY PLAN $sql") { it.getText(3) }.filter { table in it }
    }
}
