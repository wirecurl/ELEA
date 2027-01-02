package elea.store

import kotlinx.serialization.json.Json
import kotlinx.serialization.json.jsonObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.time.LocalDate

class SearchTest {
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
        Mirror(database).apply(parsed(page(libraries = listOf(library()), assets = assets.toList())), sync = 1)

    private fun found(
        vararg numbers: Int,
        query: SearchQuery = SearchQuery("x"),
    ) = database.scan { readFound(it, numbers.map(::id), query) }

    private fun Found.ids(): List<String> {
        val ids =
            database.look { it.query("SELECT key, id FROM assets") { row -> row.getLong(0) to row.getText(1) } }.toMap()
        return (0 until timeline.size).map { ids.getValue(timeline.key(it)) }
    }

    @Test
    fun `a search without its filters keeps its text`() {
        val query = SearchQuery("dog")
        assertFalse(query.isFiltered)
        for (filtered in listOf(
            query.copy(scope = Scope.SHARED),
            query.copy(kind = Kind.VIDEO),
            query.copy(favourites = true),
            query.copy(archived = true),
            query.copy(subject = Subject(place = 7)),
            query.copy(to = LocalDate.of(2024, 5, 1)),
        )) {
            assertTrue("$filtered", filtered.isFiltered)
            assertEquals(query, filtered.unfiltered)
        }
    }

    @Test
    fun `results keep the order of the server, not that of time`() {
        apply(
            asset(1, taken = "2024-05-01T12:00:00"),
            asset(2, taken = "2023-05-01T12:00:00"),
            asset(3, taken = "2025-05-01T12:00:00"),
        )
        val found = found(2, 3, 1)
        assertEquals(listOf(id(2), id(3), id(1)), found.ids())
        assertTrue(found.timeline.isRanked)
        assertEquals(emptyList<Month>(), found.timeline.months)
        assertEquals(listOf(0L, -1L, -2L), (0..2).map(found.timeline::order))
    }

    @Test
    fun `more than ten results keep their order as well`() {
        val numbers = (30 downTo 1).toList()
        apply(*numbers.map { asset(it) }.toTypedArray())
        assertEquals(numbers.map(::id), found(*numbers.toIntArray()).ids())
    }

    @Test
    fun `results the store does not have yet are counted, and take their place once they arrive`() {
        apply(asset(1), asset(3))
        val before = found(1, 2, 3)
        assertEquals(listOf(id(1), id(3)), before.ids())
        assertEquals(1, before.unknown)
        assertEquals(listOf(0L, -2L), (0..1).map(before.timeline::order))

        apply(asset(2))
        val after = found(1, 2, 3)
        assertEquals(listOf(id(1), id(2), id(3)), after.ids())
        assertEquals(0, after.unknown)
    }

    @Test
    fun `an id that is none is unknown, whatever it holds`() {
        apply(asset(1))
        val found = database.scan { readFound(it, listOf("\"]'; --", id(1)), SearchQuery("x")) }
        assertEquals(listOf(id(1)), found.ids())
        assertEquals(1, found.unknown)
        assertEquals(0, found().timeline.size)
    }

    @Test
    fun `what a change took out of the results is gone, not unknown`() {
        apply(
            asset(1, favourite = true),
            asset(2),
            asset(3, archived = true),
            asset(4, favourite = true, archived = true),
            asset(5, favourite = true, trashedAt = "2024-06-02T00:00:00Z"),
        )

        fun shown(query: SearchQuery) = found(1, 2, 3, 4, 5, query = query).also { assertEquals(0, it.unknown) }.ids()
        assertEquals(listOf(id(1), id(2)), shown(SearchQuery("x")))
        assertEquals(listOf(id(1)), shown(SearchQuery("x", favourites = true)))
        assertEquals(listOf(id(3), id(4)), shown(SearchQuery("x", archived = true)))
        assertEquals(listOf(id(4)), shown(SearchQuery("x", archived = true, favourites = true)))
    }

    @Test
    fun `leaves out what moved out of the library it searched`() {
        Mirror(database).apply(
            parsed(
                page(
                    libraries = listOf(library(), library(SHARED, "shared")),
                    assets = listOf(asset(1), asset(2, library = SHARED)),
                ),
            ),
            sync = 1,
        )

        fun found(scope: Scope) = found(1, 2, query = SearchQuery("x", scope)).ids()
        assertEquals(listOf(id(1), id(2)), found(Scope.ALL))
        assertEquals(listOf(id(1)), found(Scope.PERSONAL))
        assertEquals(listOf(id(2)), found(Scope.SHARED))

        val key =
            database.look { it.query("SELECT key FROM assets WHERE id = ?", id(1)) { r -> r.getLong(0) } }.single()
        Changes(database).enqueue(Change.SHARE, longArrayOf(key))
        assertEquals(emptyList<String>(), found(Scope.PERSONAL))
        assertEquals(listOf(id(1), id(2)), found(Scope.SHARED))
    }

    @Test
    fun `a search for people has a stack for the photos that show them all`() {
        Mirror(database).apply(
            parsed(
                page(
                    assets = listOf(asset(1, stack = 9), asset(2, stack = 9), asset(3, stack = 9), asset(4)),
                    people = listOf(person(20), person(21)),
                    faces =
                        (1..3).map { face(30 + it, asset = it, person = 20) } +
                            (2..4).map { face(40 + it, asset = it, person = 21) },
                ),
            ),
            sync = 1,
        )
        val both = found(2, 4, query = SearchQuery("x", subject = Subject(people = listOf(id(20), id(21)))))
        assertEquals(listOf(id(2)), both.ids())
        assertEquals(2, both.timeline.photos(0))
        val one = found(2, 4, query = SearchQuery("x", subject = Subject(people = listOf(id(20)))))
        assertEquals(3, one.timeline.photos(0))
    }

    @Test
    fun `leaves out what no longer belongs to the collection it searched, whose stacks hold what does`() {
        val selfie = setOf("selfie")
        apply(
            asset(1, traits = selfie, stack = 9),
            asset(2, traits = selfie, stack = 9),
            asset(3, stack = 9),
            asset(4),
        )
        val selfies = SearchQuery("x", subject = Subject(collection = PhotoCollection.SELFIES))
        val found = found(4, 2, query = selfies)
        assertEquals(listOf(id(2)), found.ids())
        assertEquals(2, found.timeline.photos(0))
        assertEquals(PlacedBy.TAKEN, found.timeline.placedBy)
    }

    private fun matching(query: SearchQuery): List<String> {
        val timeline = database.scan { readMatching(it, query) }
        return Found(timeline, 0).ids()
    }

    @Test
    fun `filters without a text leave what matches all of them, the newest first and by month`() {
        apply(
            asset(1, kind = "video", taken = "2023-05-01T12:00:00"),
            asset(2, kind = "video", taken = "2024-05-01T12:00:00", favourite = true),
            asset(3, taken = "2024-05-02T12:00:00", favourite = true),
            asset(4, kind = "video", taken = "2024-05-03T12:00:00", archived = true),
            asset(5, kind = "video", taken = "2024-05-04T12:00:00", archived = true, favourite = true),
            asset(6, kind = "video", taken = "2024-05-05T12:00:00", trashedAt = "2024-06-02T00:00:00Z"),
        )
        val videos = SearchQuery("", kind = Kind.VIDEO)
        assertEquals(listOf(id(2), id(1)), matching(videos))
        assertEquals(listOf(id(3)), matching(SearchQuery("", kind = Kind.IMAGE)))
        assertEquals(listOf(id(2)), matching(videos.copy(favourites = true)))
        assertEquals(listOf(id(5), id(4)), matching(videos.copy(archived = true)))
        assertEquals(listOf(id(5)), matching(videos.copy(archived = true, favourites = true)))
        val timeline = database.scan { readMatching(it, videos) }
        assertEquals(listOf("2024-05", "2023-05"), timeline.months.map { it.month.toString() })
    }

    @Test
    fun `the first and the last day belong to what the dates leave`() {
        apply(
            asset(1, taken = "2024-04-30T23:59:59"),
            asset(2, taken = "2024-05-01T00:00:00"),
            asset(3, taken = "2024-05-02T23:59:59"),
            asset(4, taken = "2024-05-03T00:00:00"),
            asset(5, taken = "1969-07-20T20:17:40"),
        )
        val (first, last) = LocalDate.of(2024, 5, 1) to LocalDate.of(2024, 5, 2)
        assertEquals(listOf(id(3), id(2)), matching(SearchQuery("", from = first, to = last)))
        assertEquals(listOf(id(4), id(3), id(2)), matching(SearchQuery("", from = first)))
        assertEquals(listOf(id(3), id(2), id(1), id(5)), matching(SearchQuery("", to = last)))
        val moon = LocalDate.of(1969, 7, 20)
        assertEquals(listOf(id(5)), matching(SearchQuery("", from = moon, to = moon)))
    }

    @Test
    fun `filters without a text ask for places, people and one of the libraries as well`() {
        Mirror(database).apply(
            parsed(
                page(
                    libraries = listOf(library(), library(SHARED, "shared")),
                    assets =
                        listOf(
                            asset(1, city = "Konstanz"),
                            asset(2, city = "Konstanz", kind = "video"),
                            asset(3, kind = "video"),
                            asset(4, library = SHARED),
                        ),
                    people = listOf(person(20)),
                    faces = listOf(face(30, asset = 1, person = 20), face(31, asset = 3, person = 20)),
                ),
            ),
            sync = 1,
        )
        val place = Subject(place = placeOf("Konstanz"))
        val person = Subject(people = listOf(id(20)))
        assertEquals(listOf(id(2), id(1)), matching(SearchQuery("", subject = place)))
        assertEquals(listOf(id(2)), matching(SearchQuery("", kind = Kind.VIDEO, subject = place)))
        assertEquals(listOf(id(3)), matching(SearchQuery("", kind = Kind.VIDEO, subject = person)))
        assertEquals(listOf(id(1)), matching(SearchQuery("", subject = place.copy(people = person.people))))
        assertEquals(listOf(id(4)), matching(SearchQuery("", Scope.SHARED)))
        assertEquals(emptyList<String>(), matching(SearchQuery("", Scope.SHARED, Kind.VIDEO)))
    }

    @Test
    fun `a collection goes with the other filters`() {
        apply(
            asset(1, kind = "video", live = false, taken = "2023-05-01T12:00:00", traits = setOf("screenshot")),
            asset(2, taken = "2024-05-01T12:00:00", traits = setOf("screenshot")),
            asset(3, taken = "2024-05-02T12:00:00"),
        )
        val screenshots = SearchQuery("", subject = Subject(collection = PhotoCollection.SCREENSHOTS))
        assertEquals(listOf(id(2), id(1)), matching(screenshots))
        assertEquals(listOf(id(1)), matching(screenshots.copy(kind = Kind.VIDEO)))
        assertEquals(listOf(id(2)), matching(screenshots.copy(from = LocalDate.of(2024, 1, 1))))
        assertEquals(emptyList<String>(), matching(screenshots.copy(archived = true)))
    }

    @Test
    fun `asks the server for no more than what is set`() {
        assertEquals(
            """{"text":"sunset","scope":"all","favourites":false,"archived":false,"offset":0,"limit":100}""",
            SearchQuery("  sunset ").body(0, 100).toString(),
        )
        val query =
            SearchQuery(
                "Hund am Strand",
                Scope.SHARED,
                Kind.VIDEO,
                favourites = true,
                archived = true,
                subject = Subject(place = 7, people = listOf(id(8), id(9)), PhotoCollection.LIVE_PHOTOS),
                from = LocalDate.of(2024, 1, 5),
                to = LocalDate.of(2024, 12, 31),
            )
        assertEquals(
            """{"text":"Hund am Strand","scope":"shared","kind":"video","favourites":true,"archived":true,""" +
                """"place":7,"collection":"livePhotos","people":["${id(8)}","${id(9)}"],"from":"2024-01-05","to":"2024-12-31","offset":99,"limit":500}""",
            query.body(99, 500).toString(),
        )
    }

    @Test
    fun `asks the server for stars and keywords, and how they match only when that is not all`() {
        fun asked(labels: LabelFilter) =
            SearchQuery("", subject = Subject(labels = labels)).body(0, 1).filterKeys {
                it in setOf("rating", "unrated", "keywords", "keywordsMatch")
            }

        fun json(text: String) = Json.parseToJsonElement(text).jsonObject.toMap()
        assertEquals(json("{}"), asked(LabelFilter(match = KeywordsMatch.ANY)))
        assertEquals(json("""{"rating":3}"""), asked(LabelFilter(stars = 3)))
        val zoo = LabelFilter(unrated = true, keywords = listOf("Zoo", "Käse"))
        assertEquals(json("""{"unrated":true,"keywords":["Zoo","Käse"]}"""), asked(zoo))
        assertEquals(
            json("""{"unrated":true,"keywords":["Zoo","Käse"],"keywordsMatch":"any"}"""),
            asked(zoo.copy(match = KeywordsMatch.ANY)),
        )
    }

    @Test
    fun `leaves out what lost the keyword it searched for`() {
        apply(asset(1, keywords = listOf("Zoo")), asset(2, keywords = listOf("ZOO", "Boot")), asset(3))
        val zoo = SearchQuery("x", subject = Subject(labels = LabelFilter(keywords = listOf("zoo"))))
        assertEquals(listOf(id(2), id(1)), found(3, 2, 1, query = zoo).ids())
    }

    private fun page(more: String) =
        Json.decodeFromString<SearchAnswer>("""{"assets":[{"id":"a"},{"id":"b"}],"total":2$more}""").page()

    @Test
    fun `says by which rows of text something was found, and whether only those were searched`() {
        val row = """{"parts":[{"text":"LATTE ","found":false},{"text":"2,19","found":true}],"source":"photo"}"""
        val later = """{"parts":[{"text":"x","found":true}],"source":"smell"}"""
        val answer =
            page(
                ""","pictures":"notReady","texts":[{"assetId":"a","rows":[$later,$row]},{"assetId":"b","rows":[$later]}]""",
            )
        assertEquals(listOf("a", "b"), answer.ids)
        val parts = listOf(FoundPart("LATTE ", found = false), FoundPart("2,19", found = true))
        assertEquals(mapOf("a" to listOf(FoundRow(FoundIn.PHOTO, parts))), answer.texts)
        assertEquals(PictureSearch.NOT_READY, answer.pictures)
    }

    @Test
    fun `says by which keyword something was found, after the rows of text`() {
        val parts = """[{"text":"Am ","found":false},{"text":"See","found":true}]"""
        val row = """{"parts":[{"text":"See","found":true}],"source":"caption"}"""
        val texts =
            page(
                ""","texts":[{"assetId":"a","rows":[],"keyword":$parts},{"assetId":"b","rows":[$row],"keyword":$parts}]""",
            ).texts
        val keyword =
            FoundRow(FoundIn.KEYWORD, listOf(FoundPart("Am ", found = false), FoundPart("See", found = true)))
        assertEquals(listOf(keyword), texts["a"])
        assertEquals(listOf(FoundRow(FoundIn.CAPTION, listOf(FoundPart("See", found = true))), keyword), texts["b"])
    }

    @Test
    fun `an older server says nothing of texts, a newer one perhaps more`() {
        assertEquals(emptyMap<String, List<FoundRow>>(), page("").texts)
        assertEquals(PictureSearch.SEARCHED, page("").pictures)
        assertEquals(PictureSearch.SEARCHED, page(""","pictures":"halfway"""").pictures)
    }

    @Test
    fun `remembers each search once, the latest first, and not for ever`() {
        fun recent() = database.look(::readRecentSearches)

        fun remember(text: String) = database.write { rememberSearch(it, text) }
        listOf("Hund", "Katze", "Übermut").forEach(::remember)
        remember("hund")
        assertEquals(listOf("hund", "Übermut", "Katze"), recent())

        database.write { forgetSearch(it, "Übermut") }
        database.write { forgetSearch(it, "never searched") }
        assertEquals(listOf("hund", "Katze"), recent())

        (1..25).forEach { remember("$it") }
        assertEquals((25 downTo 6).map { "$it" }, recent())
    }
}
