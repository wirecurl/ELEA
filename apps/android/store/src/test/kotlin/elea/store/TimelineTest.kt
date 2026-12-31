package elea.store

import elea.core.PhotoSize
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.Instant
import java.time.YearMonth
import java.util.Base64

class TimelineTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database

    @Before
    fun open() {
        database = Database(folder.root.resolve("library.sqlite"))
    }

    @After
    fun close() = database.close()

    private fun apply(vararg assets: String) =
        Mirror(database).apply(
            parsed(page(libraries = listOf(library(), library(SHARED, "shared")), assets = assets.toList())),
            sync = 1,
        )

    private fun timeline(view: TimelineView = TimelineView.LIBRARY) = database.scan { readTimeline(it, view) }

    private fun shown(view: TimelineView = TimelineView.LIBRARY): List<String> {
        val timeline = timeline(view)
        val ids =
            database.look { it.query("SELECT key, id FROM assets") { row -> row.getLong(0) to row.getText(1) } }.toMap()
        return (0 until timeline.size).map { ids.getValue(timeline.key(it)) }
    }

    @Test
    fun `shows the newest first by the wall clock, then by id, whatever order it arrived in`() {
        apply(
            asset(1, taken = "2024-05-01T12:00:00"),
            asset(3, taken = "2024-05-01T12:00:00.500"),
            asset(4, taken = "2024-05-01T12:00:00"),
            // Without a capture time, by when it arrived.
            asset(2, taken = null, createdAt = "2024-05-02T00:00:00Z"),
        )
        assertEquals(listOf(id(2), id(3), id(4), id(1)), shown())
    }

    @Test
    fun `an empty library has an empty timeline`() {
        val timeline = timeline()
        assertEquals(0, timeline.size)
        assertEquals(emptyList<Month>(), timeline.months)
    }

    @Test
    fun `each view shows its assets`() {
        apply(
            asset(1),
            asset(2, favourite = true),
            asset(3, favourite = true, archived = true),
            asset(4, favourite = true, trashedAt = "2024-06-02T00:00:00Z"),
            asset(5, archived = true, trashedAt = "2024-06-02T00:00:00Z"),
        )
        assertEquals(listOf(id(2), id(1)), shown(TimelineView.LIBRARY))
        assertEquals(listOf(id(2)), shown(TimelineView.FAVOURITES))
        assertEquals(listOf(id(3)), shown(TimelineView.ARCHIVE))
        assertEquals(listOf(id(5), id(4)), shown(TimelineView.TRASH))
    }

    @Test
    fun `an album shows its photos the oldest first, archived ones too, in both libraries`() {
        val file = "ab".repeat(32)
        apply(
            asset(1, taken = "2024-05-31T12:00:00"),
            asset(2, taken = "2023-12-24T18:00:00", archived = true),
            asset(3, taken = "2024-05-01T12:00:00", sha256 = file),
            asset(4, taken = "2024-05-01T12:00:00", sha256 = file, library = SHARED),
            asset(5, taken = "2024-05-02T12:00:00", trashedAt = "2024-06-02T00:00:00Z"),
            asset(6),
        )
        Mirror(database).apply(
            parsed(page(albums = listOf(album(9), album(8)), albumAssets = (1..5).map { entry(9, it) })),
            sync = 2,
        )
        val album = TimelineView.Album(id(9))

        assertEquals(listOf(id(2), id(3), id(4), id(1)), shown(album))
        val timeline = timeline(album)
        assertTrue(timeline.oldestFirst)
        assertEquals(listOf(true, false, false, false), (0..3).map(timeline::isArchived))
        assertEquals(listOf(false, false, true, false), (0..3).map(timeline::isShared))
        assertEquals(
            listOf(YearMonth.of(2023, 12) to 1, YearMonth.of(2024, 5) to 3),
            timeline.months.map { it.month to it.count },
        )
        assertEquals("another album", 0, timeline(TimelineView.Album(id(8))).size)
        assertEquals("no such album", 0, timeline(TimelineView.Album(id(7))).size)
    }

    @Test
    fun `an album made on the phone shows its photos before the server knows it`() {
        apply(asset(1), asset(2))
        val made = AlbumChange.Create("Summer")
        val key = timeline().key(0)
        Changes(database).enqueue(listOf(made, AlbumChange.Add(made.album, longArrayOf(key))))
        assertEquals(listOf(id(2)), shown(TimelineView.Album(made.album)))
    }

    @Test
    fun `tells which photos someone else added`() {
        apply(asset(1), asset(2, library = SHARED), asset(3, library = SHARED, contributor = BEN))
        val timeline = timeline()
        assertEquals(listOf(true, false, false), (0..2).map(timeline::isForeign))
        assertEquals(listOf(true, true, false), (0..2).map(timeline::isShared))
    }

    @Test
    fun `a photo in both libraries is shown once, while the shared one is shown`() {
        val file = "ab".repeat(32)
        apply(asset(1, sha256 = file), asset(2, sha256 = file, library = SHARED), asset(3))
        assertEquals(listOf(id(3), id(2)), shown())
        assertEquals(listOf(false, true), (0..1).map(timeline()::isShared))

        apply(asset(2, sha256 = file, library = SHARED, archived = true))
        assertEquals(listOf(id(3), id(1)), shown())

        apply(asset(2, sha256 = file, library = SHARED, trashedAt = "2024-06-02T00:00:00Z"))
        assertEquals(listOf(id(3), id(1)), shown())
    }

    @Test
    fun `a photo in both libraries is shown by each view that has either, and once by one that has both`() {
        val file = "ab".repeat(32)

        fun both(
            favourite: Boolean = false,
            sharedFavourite: Boolean = false,
            archived: Boolean = false,
        ) = apply(
            asset(1, sha256 = file, favourite = favourite, archived = archived),
            asset(2, sha256 = file, library = SHARED, favourite = sharedFavourite, archived = archived),
        )
        both(favourite = true)
        assertEquals("the shared one is no favourite", listOf(id(1)), shown(TimelineView.FAVOURITES))
        both(sharedFavourite = true)
        assertEquals(listOf(id(2)), shown(TimelineView.FAVOURITES))
        both(favourite = true, sharedFavourite = true)
        assertEquals(listOf(id(2)), shown(TimelineView.FAVOURITES))
        both(archived = true)
        assertEquals(listOf(id(2)), shown(TimelineView.ARCHIVE))
    }

    @Test
    fun `the same file twice in one library is two photos`() {
        val file = "ab".repeat(32)
        apply(asset(1, sha256 = file), asset(2, sha256 = file))
        assertEquals(listOf(id(2), id(1)), shown())
    }

    @Test
    fun `months hold their assets and name the places most were taken at`() {
        apply(
            asset(1, taken = "2024-05-31T23:59:59", city = "Köln"),
            asset(2, taken = "2024-05-30T10:00:00", city = "Bonn"),
            asset(3, taken = "2024-05-29T10:00:00", city = "Bonn"),
            asset(4, taken = "2024-05-28T10:00:00", city = "Aachen"),
            asset(5, taken = "2024-05-01T00:00:00"),
            asset(6, taken = "2024-04-30T23:59:59"),
            asset(7, taken = "1969-12-31T23:00:00"),
        )
        assertEquals(
            listOf(
                Month(YearMonth.of(2024, 5), 0, 5, listOf(CityName("Bonn"), CityName("Aachen")), 1),
                Month(YearMonth.of(2024, 4), 5, 1, emptyList(), 0),
                Month(YearMonth.of(1969, 12), 6, 1, emptyList(), 0),
            ),
            timeline().months,
        )
    }

    @Test
    fun `a scope shows its library, a photo in both as well`() {
        val file = "ab".repeat(32)
        apply(asset(1, sha256 = file), asset(2, sha256 = file, library = SHARED), asset(3))

        fun shown(scope: Scope) = database.scan { readTimeline(it, TimelineView.LIBRARY, scope) }.size
        assertEquals(listOf(2, 2, 1), listOf(Scope.ALL, Scope.PERSONAL, Scope.SHARED).map(::shown))
    }

    @Test
    fun `without a shared library its scope is empty and the personal one is everything`() {
        Mirror(database).apply(parsed(page(libraries = listOf(library()), assets = listOf(asset(1)))), sync = 1)

        fun shown(scope: Scope) = database.scan { readTimeline(it, TimelineView.LIBRARY, scope) }.size
        assertEquals(listOf(1, 1, 0), listOf(Scope.ALL, Scope.PERSONAL, Scope.SHARED).map(::shown))
    }

    @Test
    fun `a place shows only what was taken there`() {
        apply(asset(1, city = "Köln"), asset(2, city = "Bonn"), asset(3), asset(4, city = "Köln", archived = true))

        fun taken(city: String) =
            database
                .scan { readTimeline(it, TimelineView.LIBRARY, subject = Subject(place = placeOf(city))) }
                .months
                .map {
                    it.count to it.places
                }
        assertEquals(listOf(1 to listOf(CityName("Köln"))), taken("Köln"))
        assertEquals(emptyList<Any>(), taken("Aachen"))
    }

    /** What the trash says of each of its photos: the days from [now] on, and who else put it there. */
    private fun expiries(now: String) =
        timeline(TimelineView.TRASH).let { trash ->
            (0 until trash.size).map(trash::expiry).map { expiry ->
                checkNotNull(expiry).at?.let { (it - Instant.parse(now).toEpochMilli()) / DAY } to expiry.by
            }
        }

    @Test
    fun `the trash tells until when it keeps each photo and who put it there`() {
        val trashed = "2024-06-02T00:00:00Z"

        fun sync(days: Int) =
            Mirror(database).apply(
                parsed(
                    page(
                        libraries = listOf(library(), library(SHARED, "shared")),
                        users = listOf(user(), user(BEN, "Ben")),
                        assets =
                            listOf(
                                asset(1, library = SHARED, trashedAt = trashed, trashedBy = BEN),
                                asset(2, trashedAt = trashed, trashedBy = ME),
                                asset(3, trashedAt = trashed, trashedBy = id(77)),
                            ),
                        trashDays = days,
                    ),
                ),
                sync = 1,
            )
        sync(days = 30)
        assertEquals(listOf(30L to null, 30L to null, 30L to "Ben"), expiries(trashed))
        assertNull("elsewhere it is not asked for", timeline().run { if (size == 0) null else expiry(0) })

        sync(days = 7)
        assertEquals(listOf(7L, 7L, 7L), expiries(trashed).map { it.first })
    }

    @Test
    fun `what was put in the trash here has all its days, also what someone else put there before`() {
        val before = System.currentTimeMillis()
        Mirror(database).apply(
            parsed(
                page(
                    libraries = listOf(library(), library(SHARED, "shared")),
                    users = listOf(user(), user(BEN, "Ben")),
                    assets =
                        listOf(
                            asset(1),
                            asset(2, library = SHARED, trashedAt = "2024-06-02T00:00:00Z", trashedBy = BEN),
                        ),
                ),
            ),
            sync = 1,
        )
        val changes = Changes(database)
        val trash = timeline(TimelineView.TRASH)
        changes.enqueue(Change.RESTORE, longArrayOf(trash.key(0)))
        changes.enqueue(Change.TRASH, longArrayOf(trash.key(0), timeline(TimelineView.LIBRARY).key(1)))

        val kept = timeline(TimelineView.TRASH)
        for (expiry in (0..1).map { checkNotNull(kept.expiry(it)) }) {
            assertNull(expiry.by)
            assertTrue(checkNotNull(expiry.at) in before + 30 * DAY..System.currentTimeMillis() + 30 * DAY)
        }
    }

    @Test
    fun `packs what a tile draws`() {
        apply(
            asset(1, taken = "2024-05-04T00:00:00", kind = "video", durationMs = 65_000, size = 1920 to 1080),
            asset(2, taken = "2024-05-03T00:00:00", favourite = true, size = null, thumbhash = null),
            asset(3, taken = "2024-05-02T00:00:00", kind = "video", size = 0 to 0),
            asset(4, taken = "2024-05-01T00:00:00", durationMs = Long.MAX_VALUE, thumbhash = "AQID"),
        )
        val timeline = timeline()

        assertEquals(listOf(16f / 9, 1f, 1f, 4f / 3), (0..3).map(timeline::ratio))
        assertEquals(listOf(true, false, true, false), (0..3).map(timeline::isVideo))
        assertEquals(listOf(false, true, false, false), (0..3).map(timeline::isFavourite))
        assertEquals(listOf(65_000, null, null, Int.MAX_VALUE), (0..3).map(timeline::durationMs))
        assertArrayEquals(Base64.getDecoder().decode("3OcRJYB4d3h/iIeHeEh3eIhw+j3A"), timeline.thumbhash(0))
        assertNull(timeline.thumbhash(1))
        assertArrayEquals(byteArrayOf(1, 2, 3), timeline.thumbhash(3))
        assertEquals(2, timeline.indexOf(timeline.key(2)))
        assertEquals(-1, timeline.indexOf(-5))
    }

    @Test
    fun `a new rendition has another version`() {
        apply(asset(1))
        val before = timeline().version(0)
        apply(asset(1, favourite = true))
        assertEquals(before, timeline().version(0))
        apply(asset(1, thumbhash = "AQID"))
        assertNotEquals(before, timeline().version(0))
        assertEquals(versionOf(byteArrayOf(1, 2, 3)), timeline().version(0))
    }

    @Test
    fun `a new size of the same file counts with and without an edit`() {
        fun told(
            file: Pair<Int, Int>,
            shown: Pair<Int, Int> = file,
            edit: String? = null,
        ) = apply(asset(1, size = shown, resources = listOf(resource(0x1001, pixels = file)), edit = edit))

        fun fileSize() = database.look { readFileSize(it, id(1)) }

        told(400 to 300)
        assertEquals(4f / 3 to PhotoSize(400, 300), timeline().ratio(0) to fileSize())
        told(390 to 260)
        assertEquals(1.5f to PhotoSize(390, 260), timeline().ratio(0) to fileSize())

        val half = settings(crop = """{"left":0.0,"top":0.0,"width":0.5,"height":1.0}""")
        val edit = edit(rendering = 0x900, settings = half)
        told(400 to 300, shown = 195 to 260, edit = edit)
        told(390 to 260, shown = 195 to 260, edit = edit)
        assertEquals(0.75f to PhotoSize(390, 260), timeline().ratio(0) to fileSize())
    }
}
