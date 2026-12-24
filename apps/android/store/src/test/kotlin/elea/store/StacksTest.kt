package elea.store

import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.LocalDate

/** Stacks as every view shows them, whatever happened to their photos here or on the server. */
class StacksTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var changes: Changes
    private val trashed = "2024-06-02T00:00:00Z"
    private val libraries = listOf(library(), library(SHARED, "shared"))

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
        tombstones: List<String> = emptyList(),
    ) = Mirror(database).apply(
        parsed(page(assets.toList(), libraries, stacks = stacks, tombstones = tombstones)),
        changes.beginSync(),
    )

    /** One photo of a burst, taken at its number in seconds. */
    private fun shot(
        number: Int,
        library: String = PERSONAL,
        favourite: Boolean = false,
        archived: Boolean = false,
        trashedAt: String? = null,
        contributor: String = ME,
        city: String? = null,
        stack: Int? = 90,
    ) = asset(
        number,
        taken = "2024-05-01T12:00:0$number",
        library = library,
        favourite = favourite,
        archived = archived,
        trashedAt = trashedAt,
        contributor = contributor,
        city = city,
        stack = stack,
    )

    private fun key(number: Int) =
        database
            .look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }
            .single()

    private fun number(key: Long) =
        database
            .look { it.query("SELECT id FROM assets WHERE key = ?", key) { row -> row.getText(0) } }
            .single()
            .takeLast(4)
            .toInt(16)

    private fun change(
        change: Change,
        vararg numbers: Int,
    ) = assertTrue(changes.enqueue(change, LongArray(numbers.size) { key(numbers[it]) }))

    private fun numbers(timeline: Timeline) = (0 until timeline.size).map { number(timeline.key(it)) }

    /** The photos a timeline shows, by number, each with how many it stands for. */
    private fun shown(
        view: TimelineView = TimelineView.LIBRARY,
        scope: Scope = Scope.ALL,
        subject: Subject = Subject.ANY,
    ): List<Pair<Int, Int>> {
        val timeline = database.scan { readTimeline(it, view, scope, subject) }
        return numbers(timeline).mapIndexed { index, number -> number to timeline.photos(index) }
    }

    private fun stack(
        number: Int,
        view: TimelineView = TimelineView.LIBRARY,
        scope: Scope = Scope.ALL,
        subject: Subject = Subject.ANY,
    ) = database.look { readStack(it, key(number), view, scope, subject) }

    /** The photos of the stack, the key photo or 0, and what shows in place of the photo asked for. */
    private fun opened(
        number: Int,
        view: TimelineView = TimelineView.LIBRARY,
        scope: Scope = Scope.ALL,
    ) = stack(number, view, scope)?.let {
        Triple(numbers(it.photos), it.keyPhoto?.let(::number) ?: 0, number(it.current))
    }

    @Test
    fun `a stack shows once, as its key photo`() {
        apply(shot(1), shot(2), shot(3), shot(4, stack = null), stacks = listOf(stack(90, keyAsset = 2)))
        assertEquals(listOf(4 to 1, 2 to 3), shown())
        val timeline = database.scan { readTimeline(it, TimelineView.LIBRARY) }
        assertEquals("the month counts it once", listOf(2), timeline.months.map { it.count })
        assertEquals(Triple(listOf(1, 2, 3), 2, 3), opened(3))
        assertNull("a photo on its own", opened(4))
    }

    @Test
    fun `without its key photo a stack shows as the earliest that is left`() {
        val stacks = listOf(stack(90, keyAsset = 2))
        apply(shot(1), shot(2, trashedAt = trashed), shot(3), stacks = stacks)
        assertEquals(listOf(1 to 2), shown())
        assertEquals(Triple(listOf(1, 3), 0, 3), opened(2))

        apply(shot(2, archived = true))
        assertEquals(listOf(1 to 2), shown())
        assertEquals("the archive has the rest of it", listOf(2 to 1), shown(TimelineView.ARCHIVE))

        apply(shot(1, archived = true))
        assertEquals(listOf(3 to 1), shown())
        assertEquals(listOf(2 to 2), shown(TimelineView.ARCHIVE))
        assertEquals(Triple(listOf(1, 2), 2, 1), opened(1, TimelineView.ARCHIVE))
    }

    @Test
    fun `one that has no capture time comes last, whenever it arrived`() {
        apply(
            asset(1, taken = null, createdAt = "2001-01-01T00:00:00Z", stack = 90),
            asset(3, taken = "1969-05-01T12:00:00", stack = 90),
            asset(2, taken = "1969-05-01T12:00:00", stack = 90),
            stacks = listOf(stack(90, keyAsset = 7)),
        )
        assertEquals("its key photo has not arrived", listOf(2 to 3), shown())
        assertEquals(Triple(listOf(2, 3, 1), 0, 1), opened(1))
    }

    @Test
    fun `a stack whose row has not arrived yet, or is gone, does no harm`() {
        apply(shot(1), shot(2))
        assertEquals(listOf(1 to 2), shown())

        apply(stacks = listOf(stack(90, keyAsset = 2)))
        assertEquals(listOf(2 to 2), shown())

        apply(tombstones = listOf(gone("stack", id(90))))
        assertEquals(listOf(2 to 1, 1 to 1), shown())
        assertNull(opened(1))
    }

    @Test
    fun `what is left out of a view leaves its stack there`() {
        val stacks = listOf(stack(90, keyAsset = 1))
        apply(shot(1), shot(2, favourite = true), shot(3, favourite = true), stacks = stacks)
        assertEquals(listOf(2 to 2), shown(TimelineView.FAVOURITES))
        assertEquals(Triple(listOf(2, 3), 0, 2), opened(1, TimelineView.FAVOURITES))
        apply(shot(2), shot(3))
        assertNull("nothing of it is left there", opened(2, TimelineView.FAVOURITES))
    }

    @Test
    fun `albums and the trash show every photo of a stack`() {
        apply(
            shot(1),
            shot(2),
            shot(3, trashedAt = trashed),
            shot(4, trashedAt = trashed),
            stacks = listOf(stack(90, 1)),
        )
        Mirror(database).apply(
            parsed(page(albums = listOf(album(9)), albumAssets = (1..2).map { entry(9, it) })),
            changes.beginSync(),
        )
        val album = TimelineView.Album(id(9))
        assertEquals(listOf(1 to 1, 2 to 1), shown(album))
        assertEquals(listOf(4 to 1, 3 to 1), shown(TimelineView.TRASH))
        assertNull(opened(1, album))
        assertNull(opened(3, TimelineView.TRASH))
    }

    @Test
    fun `a stack that is in both libraries shows once, the photos the shared one lacks as well`() {
        val files = (1..3).map { "%064x".format(it) }

        fun twin(
            number: Int,
            of: Int,
        ) = asset(number, "2024-05-01T12:00:0$of", SHARED, sha256 = files[of - 1], stack = 91)
        apply(
            shot(1),
            shot(2),
            shot(3),
            twin(11, of = 1),
            twin(12, of = 2),
            stacks = listOf(stack(90, keyAsset = 1), stack(91, keyAsset = 12, library = SHARED)),
        )
        assertEquals(listOf(3 to 1, 12 to 2), shown())
        assertEquals(listOf(1 to 3), shown(scope = Scope.PERSONAL))
        assertEquals(listOf(12 to 2), shown(scope = Scope.SHARED))
    }

    @Test
    fun `a photo on its way to the other library leaves its stack at once and comes back when refused`() {
        apply(shot(1), shot(2), shot(3), shot(4), stacks = listOf(stack(90, keyAsset = 2)))
        change(Change.SHARE, 2, 3)

        assertEquals(listOf(2 to 2, 1 to 2), shown())
        assertEquals("moved, it is still there", Triple(listOf(2, 3), 2, 3), opened(3))
        assertEquals("out of sight, the next one is", Triple(listOf(1, 4), 0, 4), opened(3, scope = Scope.PERSONAL))

        changes.refused(checkNotNull(changes.next()), "move_forbidden")
        assertEquals(listOf(2 to 4), shown())
    }

    @Test
    fun `a place has the photos of a stack that were taken there, and counts a stack once`() {
        apply(
            shot(1, city = "Köln"),
            shot(2, city = "Bonn"),
            shot(3, city = "Bonn"),
            shot(4, city = "Bonn", stack = null),
            stacks = listOf(stack(90, keyAsset = 1)),
        )
        assertEquals(listOf(1 to 1), shown(subject = Subject(place = placeOf("Köln"))))
        assertEquals(listOf(4 to 1, 2 to 2), shown(subject = Subject(place = placeOf("Bonn"))))
        assertEquals(listOf(2, 3), stack(3, subject = Subject(place = placeOf("Bonn")))?.let { numbers(it.photos) })

        val places = database.scan { readPlaces(it, Scope.ALL) }
        assertEquals(listOf("Bonn" to 1, "Köln" to 1), places.map { it.place.city to it.count })
        assertEquals(listOf(4, 1), places.map { number(it.cover.key) })
    }

    @Test
    fun `a memory has a stack once, on the day of the photo it shows as`() {
        apply(
            asset(1, taken = "2024-12-23T23:59:59", stack = 90),
            asset(2, taken = "2024-12-24T00:00:00", stack = 90),
            asset(3, taken = "2023-12-23T12:00:00", stack = 91),
            asset(4, taken = "2023-12-23T12:00:01", stack = 91),
            stacks = listOf(stack(90, keyAsset = 2), stack(91, keyAsset = 4)),
        )

        fun years(day: Int) =
            database
                .scan { readMemories(it, LocalDate.of(2026, 12, day), Scope.ALL) }
                .map { Triple(it.year, it.count, number(it.cover.single().key)) }
        assertEquals(listOf(Triple(2023, 1, 4)), years(23))
        assertEquals(listOf(Triple(2024, 1, 2)), years(24))
        val memory = database.scan { readMemory(it, LocalDate.of(2026, 12, 23), 2023, Scope.ALL) }
        assertEquals(2, memory.photos(0))
    }

    @Test
    fun `a search keeps the photo that matches best and tells how many are in its stack`() {
        apply(shot(1), shot(2), shot(3, trashedAt = trashed), shot(4, stack = null), stacks = listOf(stack(90, 1)))
        val found = database.scan { readFound(it, listOf(id(2), id(4), id(8)), SearchQuery("dog")) }
        assertEquals(listOf(2, 4), numbers(found.timeline))
        assertEquals(listOf(2, 1), (0..1).map(found.timeline::photos))
        assertEquals(1, found.unknown)
    }

    @Test
    fun `another key photo shows at once, also after the next ones, and goes when refused`() {
        apply(shot(1), shot(2), shot(3), stacks = listOf(stack(90, keyAsset = 1)))
        change(Change.MAKE_KEY_PHOTO, 2)
        assertEquals(listOf(2 to 3), shown())
        change(Change.MAKE_KEY_PHOTO, 3)
        assertEquals(listOf(3 to 3), shown())
        assertEquals(Triple(listOf(1, 2, 3), 3, 1), opened(1))
        assertEquals("it is already", false, changes.enqueue(Change.MAKE_KEY_PHOTO, longArrayOf(key(3))))

        val first = checkNotNull(changes.next())
        assertEquals("""{"type":"setStackKey","assetId":"${id(2)}"}""", first.command().toString())
        changes.sent(first.id)
        changes.refused(checkNotNull(changes.next()), "asset_not_stacked")
        assertEquals("the one before it was taken", listOf(2 to 3), shown())

        apply(stacks = listOf(stack(90, keyAsset = 2)))
        assertEquals(listOf(2 to 3), shown())
        assertEquals(0, database.look { it.query("SELECT 1 FROM changes") { } }.size)
    }

    @Test
    fun `a key photo picked here that then goes away leaves the earliest`() {
        apply(shot(1), shot(2), shot(3), stacks = listOf(stack(90, keyAsset = 2)))
        change(Change.MAKE_KEY_PHOTO, 3)
        change(Change.TRASH, 3)
        assertEquals(listOf(1 to 2), shown())
        assertEquals(0, opened(1)?.second)
    }

    @Test
    fun `a photo that leaves gives way to the one after it, the last one to the one before`() {
        apply(shot(1), shot(2), shot(3), stacks = listOf(stack(90, keyAsset = 2)))
        change(Change.TRASH, 2)
        assertEquals(3, opened(2)?.third)
        change(Change.TRASH, 3)
        assertEquals(1, opened(3)?.third)
        assertEquals("one is left, which is no stack any more", listOf(1 to 1), shown())
        change(Change.TRASH, 1)
        assertNull(opened(3))
    }

    @Test
    fun `gathers all photos of the stacks that a view shows, and nothing it leaves out`() {
        apply(
            shot(1),
            shot(2),
            shot(3, archived = true),
            shot(4, stack = null),
            shot(5, stack = null),
            shot(6, library = SHARED, stack = 91),
            shot(7, library = SHARED, stack = 91, contributor = BEN),
            stacks = listOf(stack(90, keyAsset = 2), stack(91, keyAsset = 6, library = SHARED)),
        )

        fun gathered(
            view: TimelineView,
            vararg numbers: Int,
        ) = database.look {
            readWithStacks(it, LongArray(numbers.size) { at -> key(numbers[at]) }, view, Scope.ALL, Subject.ANY)
        }
        val all = gathered(TimelineView.LIBRARY, 2, 4, 6)
        assertEquals(listOf(7, 6, 4, 2, 1), numbers(all))
        assertEquals(listOf(true, false, false, false, false), (0..4).map(all::isForeign))
        assertEquals(emptyList<Int>(), numbers(gathered(TimelineView.TRASH, 1)))

        Mirror(database).apply(
            parsed(page(albums = listOf(album(9)), albumAssets = listOf(entry(9, 1), entry(9, 2)))),
            changes.beginSync(),
        )
        assertEquals(listOf(2), numbers(gathered(TimelineView.Album(id(9)), 2)))
    }

    @Test
    fun `a stack is found by any of its photos, shown as the key photo if that is one of them`() {
        apply(
            shot(1),
            shot(2, favourite = true),
            asset(3, kind = "video", taken = "2024-05-02T00:00:01", stack = 90),
            asset(4, kind = "video", taken = "2024-05-02T00:00:02", stack = 90),
            stacks = listOf(stack(90, keyAsset = 2)),
        )

        fun matching(query: SearchQuery) = database.scan { readMatching(it, query) }
        val photos = matching(SearchQuery("", kind = Kind.IMAGE))
        assertEquals(listOf(2), numbers(photos))
        val videos = matching(SearchQuery("", kind = Kind.VIDEO))
        assertEquals(listOf(3), numbers(videos))
        assertEquals(listOf(4, 4), listOf(photos.photos(0), videos.photos(0)))
        assertEquals(listOf(3), numbers(matching(SearchQuery("", from = LocalDate.of(2024, 5, 2)))))
        assertEquals(emptyList<Int>(), numbers(matching(SearchQuery("", from = LocalDate.of(2024, 5, 3)))))
    }

    @Test
    fun `reads the stacks and what waits from their indexes, and all assets once, in their order`() {
        val sql = selectStacked(timelineColumns(STACKED_PHOTOS), shownIn(TimelineView.LIBRARY, Scope.ALL))
        val plan =
            database.look { connection ->
                connection.query("EXPLAIN QUERY PLAN $sql ORDER BY a.taken_at DESC, a.id DESC") { it.getText(3) }
            }
        assertEquals(
            listOf(
                "SCAN c",
                "SEARCH a USING INDEX assets_by_stack (stack_id>?)",
                "SCAN a USING INDEX assets_by_time",
            ),
            plan.filter { Regex("(SCAN|SEARCH) [ac]\\b.*").matches(it) },
        )
    }
}
