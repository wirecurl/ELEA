package elea.store

import elea.media.CAMERA_FOLDER
import elea.media.Clock
import elea.media.FakePhone
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset

class GlimpseTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val today = LocalDate.of(2026, 12, 23)
    private val clock = Clock()
    private lateinit var database: Database

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
    }

    @After
    fun close() = database.close()

    private fun apply(vararg assets: String) =
        Mirror(database).apply(parsed(page(libraries = listOf(library()), assets = assets.toList())), sync = 1)

    private fun onPhone(taken: String) {
        val media = FakePhone(clock)
        media.add("new.jpg", taken = Instant.parse(taken).toEpochMilli())
        val phone = Phone(database, MutableStateFlow(0L), {}, clock) { ZoneOffset.UTC }
        runBlocking { phone.update(media, setOf(CAMERA_FOLDER)) }
    }

    private fun glimpse(day: LocalDate = today) = database.scan { readGlimpse(it, day) }

    private fun shown(day: LocalDate = today) = glimpse(day).instead?.cover?.key

    private fun keyOf(number: Int) =
        database.scan { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) }.single() }

    @Test
    fun `an empty library has nothing to show`() = assertEquals(Glimpse(emptyList(), null), glimpse())

    @Test
    fun `memories leave no room for anything else`() {
        apply(asset(1, "2023-12-23T12:00:00"), asset(2, "2026-05-01T12:00:00", favourite = true))
        assertEquals(listOf(2023), glimpse().memories.map { it.year })
        assertNull(glimpse().instead)
    }

    @Test
    fun `shows the latest without memories and favourites`() {
        apply(asset(1, "2026-05-01T12:00:00"), asset(2, "2026-06-01T12:00:00"))
        assertEquals(keyOf(2), shown())
        assertEquals(LocalDate.of(2026, 6, 1), glimpse().instead?.day)
        assertEquals(false, glimpse().instead?.isFavourite)
    }

    @Test
    fun `the latest may be on the phone alone`() {
        onPhone("2026-07-01T12:00:00Z")
        assertEquals(LocalDate.of(2026, 7, 1), glimpse().instead?.day)
        apply(asset(1, "2026-05-01T12:00:00"))
        assertEquals(LocalDate.of(2026, 7, 1), glimpse().instead?.day)
    }

    @Test
    fun `what is in the trash or archived is not shown`() {
        apply(
            asset(1, "2026-05-01T12:00:00"),
            asset(2, "2026-06-01T12:00:00", trashedAt = "2026-06-02T00:00:00Z", favourite = true),
            asset(3, "2026-06-03T12:00:00", archived = true),
        )
        assertEquals(keyOf(1), shown())
    }

    @Test
    fun `shows another favourite on other days, but one all day long`() {
        val favourites = (1..12).map { asset(it, "2026-05-%02dT12:00:00".format(it), favourite = true) }
        apply(*favourites.toTypedArray(), asset(20, "2026-06-01T12:00:00"))
        assertEquals(true, glimpse().instead?.isFavourite)
        assertEquals(shown(), shown())
        val month = (0L until 30).map { checkNotNull(shown(today.minusMonths(1).plusDays(it))) }
        assertTrue("shows ${month.distinct().size} of 12 in a month", month.distinct().size >= 8)
    }

    @Test
    fun `a new favourite takes the place of the one shown on few days`() {
        val favourites = (1..12).map { asset(it, "2026-05-%02dT12:00:00".format(it), favourite = true) }
        apply(*favourites.toTypedArray())
        val days = (0L until 60).map(LocalDate.of(2026, 7, 1)::plusDays)
        val before = days.map(::shown)
        apply(asset(13, "2026-06-01T12:00:00", favourite = true))
        val after = days.map(::shown)
        val added = keyOf(13)
        days.indices.filter { after[it] != before[it] }.forEach { assertEquals(added, after[it]) }
        assertTrue(before.zip(after).count { (old, new) -> old != new } < days.size / 4)
    }
}
