package elea.store

import elea.core.PhotoEdit
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.time.Instant
import java.time.YearMonth
import java.time.ZoneOffset
import java.time.temporal.ChronoUnit
import kotlin.random.Random

/** The collections of the store by the cases the server is tested with, and what only the phone has to deal with. */
class CollectionsTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var database: Database
    private lateinit var changes: Changes

    /** Midnight in UTC, which what is recent goes by. */
    private val midnight = Instant.now().truncatedTo(ChronoUnit.DAYS)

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
        parsed(page(assets.toList(), listOf(library(), library(SHARED, "shared")), stacks = stacks)),
        changes.beginSync(),
    )

    private fun timeline(
        collection: PhotoCollection,
        scope: Scope = Scope.ALL,
        view: TimelineView = TimelineView.LIBRARY,
    ) = database.scan { readTimeline(it, view, scope, Subject(collection = collection)) }

    private fun numbers(timeline: Timeline): List<Int> {
        val ids =
            database.look { it.query("SELECT key, id FROM assets") { row -> row.getLong(0) to row.getText(1) } }.toMap()
        return (0 until timeline.size).map { ids.getValue(timeline.key(it)).takeLast(4).toInt(16) }
    }

    private fun shown(
        collection: PhotoCollection,
        scope: Scope = Scope.ALL,
    ) = numbers(timeline(collection, scope))

    private fun key(number: Int) =
        database.look { it.query("SELECT key FROM assets WHERE id = ?", id(number)) { row -> row.getLong(0) } }.single()

    private fun gathered(scope: Scope = Scope.ALL) = database.scan { readCollections(it, scope) }

    /** The list says of every collection what its timeline shows, and leaves out the empty ones. */
    private fun assertAgrees() =
        Scope.entries.forEach { scope ->
            val expected =
                PhotoCollection.entries.mapNotNull { collection ->
                    val timeline = timeline(collection, scope)
                    if (timeline.size == 0) null else CollectionSummary(collection, timeline.size, coverAt(timeline, 0))
                }
            assertEquals("$scope", expected, gathered(scope).all)
        }

    /** See `Collection` in `crates/protocol`. */
    @Serializable
    private class Cases(
        val assets: List<CaseAsset>,
        val stacks: List<CaseStack>,
        val shown: List<Shown>,
    )

    @Serializable
    private class CaseAsset(
        val name: String,
        val taken: String,
        val file: Int,
        val library: String = "personal",
        val by: String = "anna",
        val video: Boolean = false,
        val takenByContributor: Boolean = false,
        val traits: Set<String> = emptySet(),
        val archived: Boolean = false,
        val trashed: Boolean = false,
        val stack: String? = null,
        val added: Long = -400 * 86_400L,
        val edited: Map<String, Long> = emptyMap(),
    )

    @Serializable
    private class CaseStack(
        val name: String,
        val kind: String,
        val key: String,
    )

    @Serializable
    private class Shown(
        val scope: String,
        val collection: String,
        val assets: List<String>,
    )

    @Test
    fun `each shows what it does on the server`() {
        val cases =
            Json.decodeFromString<Cases>(File("../../../crates/protocol/collection-cases.json").readText())
        val names = cases.assets.map { it.name }
        val libraries = mapOf("personal" to PERSONAL, "shared" to SHARED)
        val members = mapOf("anna" to ME, "ben" to BEN)
        val stacks = cases.stacks.map { it.name }

        fun libraryOf(asset: String) = libraries.getValue(cases.assets.single { it.name == asset }.library)
        apply(
            *cases.assets
                .mapIndexed { number, asset ->
                    val file = "%064x".format(asset.file)
                    asset(
                        number,
                        taken = "${asset.taken}T12:00:00",
                        library = libraries.getValue(asset.library),
                        kind = if (asset.video) "video" else "image",
                        archived = asset.archived,
                        trashedAt = if (asset.trashed) "2024-06-02T00:00:00Z" else null,
                        thumbhash = null,
                        stack = asset.stack?.let { 0x900 + stacks.indexOf(it) },
                        createdAt = "${midnight.plusSeconds(asset.added)}",
                        contributor = members.getValue(asset.by),
                        live = "live" in asset.traits,
                        resources = listOf(resource(number + 0x1000, sha256 = file, raw = "raw" in asset.traits)),
                        edit = if (asset.edited.isEmpty()) null else edit(state = "pending"),
                        takenByContributor = asset.takenByContributor,
                        traits = asset.traits,
                        ownEditAt = asset.edited["anna"]?.let { "${midnight.plusSeconds(it)}" },
                    )
                }.toTypedArray(),
            stacks =
                cases.stacks.mapIndexed { index, stack ->
                    stack(0x900 + index, names.indexOf(stack.key), libraryOf(stack.key), stack.kind)
                },
        )

        assertEquals(PhotoCollection.entries.size * Scope.entries.size, cases.shown.size)
        cases.shown.forEach { case ->
            val collection = PhotoCollection.entries.single { it.key == case.collection }
            val scope = Scope.entries.single { it.key == case.scope }
            assertEquals("${case.collection} of ${case.scope}", case.assets, shown(collection, scope).map(names::get))
        }
        assertAgrees()
    }

    @Test
    fun `the list agrees with the timelines whatever a library holds`() {
        val random = Random(7)
        val traits = listOf("selfie", "panorama", "screenshot", "document", "receipt", "handwriting", "qrCode")
        repeat(20) {
            val stacks = (0 until 6).map { listOf(PERSONAL, SHARED).random(random) }
            val assets =
                (0 until 60).map { number ->
                    val stack = random.nextInt(24).takeIf { it < stacks.size }
                    asset(
                        number,
                        taken = "2024-05-0${random.nextInt(1, 4)}T12:00:00",
                        library = stack?.let(stacks::get) ?: listOf(PERSONAL, SHARED).random(random),
                        kind = if (random.nextInt(5) == 0) "video" else "image",
                        archived = random.nextInt(8) == 0,
                        trashedAt = if (random.nextInt(8) == 0) "2024-06-02T00:00:00Z" else null,
                        stack = stack?.let { 0x900 + it },
                        createdAt = "${midnight.minusSeconds(random.nextLong(60) * 86_400)}",
                        contributor = listOf(ME, BEN).random(random),
                        live = random.nextBoolean(),
                        resources =
                            listOf(
                                resource(
                                    number + 0x1000,
                                    sha256 = "%064x".format(random.nextInt(30)),
                                    raw = random.nextInt(4) == 0,
                                ),
                            ),
                        edit = edit(state = "pending"),
                        takenByContributor = random.nextBoolean(),
                        traits = traits.filterTo(HashSet()) { random.nextBoolean() },
                        ownEditAt = "${midnight.minusSeconds(random.nextLong(60) * 86_400)}",
                    )
                }
            apply(
                *assets.toTypedArray(),
                stacks =
                    stacks.mapIndexed { index, library ->
                        stack(0x900 + index, random.nextInt(60), library, listOf("burst", "bracket").random(random))
                    },
            )
            assertAgrees()
        }
    }

    @Test
    fun `an empty library has no collections`() {
        assertEquals(Collections(emptyList(), complete = false, isTold = null), gathered())
        apply()
        assertEquals(Collections(emptyList(), complete = true, isTold = null), gathered())
    }

    @Test
    fun `months go by when photos were added or edited, and tiles still say when they were taken`() {
        val added = midnight.minusSeconds(86_400)
        val edited = midnight.minusSeconds(3 * 86_400)
        apply(asset(1, createdAt = "$added", city = "Bonn", edit = edit(), ownEditAt = "$edited"))
        val taken = Instant.parse("2024-05-01T12:00:00Z").toEpochMilli()

        fun assertPlaced(
            at: Instant,
            by: PlacedBy,
            timeline: Timeline,
        ) {
            assertEquals(by, timeline.placedBy)
            val month = Month(YearMonth.from(at.atOffset(ZoneOffset.UTC)), 0, 1, listOf(CityName("Bonn")), 0)
            assertEquals(listOf(month), timeline.months)
            assertEquals(at.toEpochMilli() to taken, timeline.order(0) to timeline.takenAt(0))
        }
        assertPlaced(added, PlacedBy.ADDED, timeline(PhotoCollection.RECENTLY_ADDED))
        assertPlaced(edited, PlacedBy.EDITED, timeline(PhotoCollection.RECENTLY_EDITED))
        assertPlaced(Instant.ofEpochMilli(taken), PlacedBy.TAKEN, timeline(PhotoCollection.TAKEN_BY_ME))
    }

    @Test
    fun `the archive and the favourites have collections, too`() {
        apply(
            asset(1, traits = setOf("selfie"), archived = true),
            asset(2, traits = setOf("selfie"), favourite = true),
            asset(3, traits = setOf("selfie")),
        )

        fun shown(view: TimelineView) = numbers(timeline(PhotoCollection.SELFIES, view = view))
        assertEquals(listOf(1), shown(TimelineView.ARCHIVE))
        assertEquals(listOf(2), shown(TimelineView.FAVOURITES))
    }

    @Test
    fun `a stack opens with what fits of it`() {
        apply(
            asset(1, taken = "2024-05-01T12:00:01", stack = 0x900),
            asset(2, taken = "2024-05-01T12:00:02", stack = 0x900, traits = setOf("selfie")),
            asset(3, taken = "2024-05-01T12:00:03", stack = 0x900, traits = setOf("selfie")),
            stacks = listOf(stack(0x900, keyAsset = 1)),
        )
        val selfies = Subject(collection = PhotoCollection.SELFIES)
        val timeline = timeline(PhotoCollection.SELFIES)
        assertEquals(listOf(2) to 2, numbers(timeline) to timeline.photos(0))
        val stack = database.look { readStack(it, timeline.key(0), TimelineView.LIBRARY, Scope.ALL, selfies) }
        assertEquals(listOf(2, 3), stack?.let { numbers(it.photos) })
        assertNull(stack?.keyPhoto)
    }

    @Test
    fun `an edit counts at once, and no longer when it is taken back`() {
        val before = midnight.minusSeconds(40 * 86_400)
        apply(
            asset(1),
            asset(2, edit = edit(), ownEditAt = "$before"),
            asset(3, edit = edit(), ownEditAt = "$midnight"),
        )
        assertEquals(listOf(3), shown(PhotoCollection.RECENTLY_EDITED))

        val turned = checkNotNull(changes.enqueue(EditChange.Turn(1), longArrayOf(key(1), key(2))))
        assertEquals("both were just now", listOf(2, 1, 3), shown(PhotoCollection.RECENTLY_EDITED))
        assertAgrees()

        changes.enqueue(EditChange.Reset, longArrayOf(key(3)))
        assertEquals("shows its file again", listOf(2, 1), shown(PhotoCollection.RECENTLY_EDITED))

        changes.enqueue(turned)
        assertEquals("the edit of 2 is the one from before", emptyList<Int>(), shown(PhotoCollection.RECENTLY_EDITED))
        assertAgrees()

        changes.enqueue(EditChange.Set(PhotoEdit(quarterTurns = 2), "{}"), longArrayOf(key(1)))
        assertEquals(listOf(1), shown(PhotoCollection.RECENTLY_EDITED))
    }

    @Test
    fun `what waits for the server counts as it shows here`() {
        apply(
            asset(1, traits = setOf("selfie")),
            asset(2, traits = setOf("selfie"), live = true),
            asset(3, taken = "2024-05-02T12:00:00", stack = 0x900),
            asset(4, taken = "2024-05-03T12:00:00", stack = 0x900),
            stacks = listOf(stack(0x900, keyAsset = 3)),
        )
        changes.enqueue(Change.ARCHIVE, longArrayOf(key(1)))
        assertEquals(listOf(2), shown(PhotoCollection.SELFIES))
        changes.enqueue(Change.MAKE_KEY_PHOTO, longArrayOf(key(4)))
        assertEquals(listOf(4), shown(PhotoCollection.BURSTS))
        assertEquals(listOf(2), shown(PhotoCollection.LIVE_PHOTOS))
        changes.enqueue(EditChange.Turn(1), longArrayOf(key(2)))
        assertEquals("one with an edit stands still", emptyList<Int>(), shown(PhotoCollection.LIVE_PHOTOS))
        assertAgrees()
        assertTrue(changes.waiting() > 0)
    }

    @Test
    fun `nothing is said of collections as long as a photo came from a server without them`() {
        apply(asset(1, traits = setOf("selfie")), asset(2, takenByContributor = null))
        assertNull(gathered().all)
        assertEquals(false, database.look(::knowsCollections))
        apply(asset(2))
        assertEquals(listOf(1), shown(PhotoCollection.SELFIES))
        assertAgrees()
    }
}
