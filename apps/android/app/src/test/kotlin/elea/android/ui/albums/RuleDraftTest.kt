package elea.android.ui.albums

import elea.android.ui.people.person
import elea.store.AlbumRule
import elea.store.KeywordsMatch
import elea.store.Kind
import elea.store.LabelFilter
import elea.store.PhotoCollection
import elea.store.RuleTime
import elea.store.Scope
import elea.store.SearchQuery
import elea.store.SpanUnit
import elea.store.Subject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.time.LocalDate

class RuleDraftTest {
    private val today = LocalDate.of(2026, 5, 31)
    private val day = LocalDate.of(2024, 2, 29)
    private val none = TimeDraft.of(null, today)

    @Test
    fun `a time comes back as it was`() {
        listOf(
            null,
            RuleTime.Year(1800),
            RuleTime.Dates(day, null),
            RuleTime.Dates(null, day),
            RuleTime.Dates(day, day),
            RuleTime.Last(1000, SpanUnit.DAYS),
        ).forEach {
            val draft = TimeDraft.of(it, today)
            assertNull("$it", draft.problem)
            assertEquals(it, draft.time)
        }
    }

    @Test
    fun `begins with this year and the last twelve months`() {
        assertEquals(RuleTime.Year(2026), none.copy(mode = TimeMode.YEAR).time)
        assertEquals(RuleTime.Last(12, SpanUnit.MONTHS), none.copy(mode = TimeMode.LAST).time)
    }

    @Test
    fun `what is wrong with one mode does not matter to another`() {
        val wrong = none.copy(year = "", count = "0", from = day, to = day.minusDays(1))
        assertEquals(
            listOf(null, TimeProblem.YEAR, TimeProblem.ORDER, TimeProblem.COUNT),
            TimeMode.entries.map { wrong.copy(mode = it).problem },
        )
    }

    @Test
    fun `takes the years, days and numbers the server takes`() {
        fun year(typed: String) = none.copy(mode = TimeMode.YEAR, year = typed).problem

        fun count(typed: String) = none.copy(mode = TimeMode.LAST, count = typed).problem
        assertEquals(
            listOf(TimeProblem.YEAR, null, null, TimeProblem.YEAR),
            listOf("1799", "1800", "9998", "9999").map(::year),
        )
        assertEquals(
            listOf(TimeProblem.COUNT, TimeProblem.COUNT, null, null, TimeProblem.COUNT),
            listOf("", "0", "1", "1000", "1001").map(::count),
        )
        assertEquals(TimeProblem.NO_DAY, none.copy(mode = TimeMode.DATES).problem)
    }

    @Test
    fun `only digits are typed, and no more than needed`() {
        assertEquals("2024", digits("2 0-2.4"))
        assertEquals("1234", digits("123456"))
        assertEquals("", digits("٣"))
    }

    @Test
    fun `offers each name once, and nobody hidden or without one`() {
        val people =
            listOf(
                person("Cleo", shared = true),
                person("Anna"),
                person("Anna", id = "shared", shared = true),
                person("Ben", hidden = true),
                person(null, id = "x"),
            )

        fun offered(vararg chosen: String) =
            nameable(people, chosen.toList(), String.CASE_INSENSITIVE_ORDER).map { it.person.id }
        assertEquals(listOf("Anna", "Cleo"), offered())
        assertEquals("the one a rule names stands for both", listOf("shared", "Cleo"), offered("shared"))
        assertEquals(
            "whoever a rule names can be taken out",
            setOf("Anna", "Ben", "Cleo", "x"),
            offered("Ben", "x").toSet(),
        )
        assertEquals("also both", setOf("Anna", "shared", "Cleo"), offered("Anna", "shared").toSet())
    }

    @Test
    fun `an album takes over the filters of a search and not its words`() {
        val search =
            SearchQuery(
                "beach",
                Scope.SHARED,
                Kind.VIDEO,
                favourites = true,
                subject = Subject(place = 7, people = listOf("anna", "ben"), PhotoCollection.PANORAMAS),
                from = day,
            )
        assertEquals(
            AlbumRule(
                Scope.SHARED,
                people = listOf("anna", "ben"),
                time = RuleTime.Dates(day, null),
                places = listOf(7),
                kind = Kind.VIDEO,
                favourites = true,
                collection = PhotoCollection.PANORAMAS,
            ),
            search.rule(),
        )
    }

    @Test
    fun `each filter alone is enough for an album`() {
        listOf(
            SearchQuery("", kind = Kind.IMAGE) to AlbumRule(kind = Kind.IMAGE),
            SearchQuery("", favourites = true) to AlbumRule(favourites = true),
            SearchQuery("", subject = Subject(place = 0)) to AlbumRule(places = listOf(0)),
            SearchQuery("", subject = Subject(people = listOf("anna"))) to AlbumRule(people = listOf("anna")),
            SearchQuery("", subject = Subject(collection = PhotoCollection.RAW)) to
                AlbumRule(collection = PhotoCollection.RAW),
            SearchQuery("", subject = Subject(labels = LabelFilter(stars = 3))) to AlbumRule(rating = 3),
            SearchQuery("", subject = Subject(labels = LabelFilter(unrated = true))) to AlbumRule(unrated = true),
            SearchQuery("", subject = Subject(labels = LabelFilter(keywords = listOf("Zoo")))) to
                AlbumRule(keywords = listOf("Zoo")),
            SearchQuery("", to = day) to AlbumRule(time = RuleTime.Dates(null, day)),
        ).forEach { (search, rule) -> assertEquals(rule, search.rule()) }
    }

    @Test
    fun `an album has all of several keywords or any of them, as the search did`() {
        KeywordsMatch.entries.forEach { match ->
            val labels = LabelFilter(keywords = listOf("Zoo", "Käse"), match = match)
            assertEquals(
                AlbumRule(keywords = labels.keywords, keywordsMatch = match),
                SearchQuery("", subject = Subject(labels = labels)).rule(),
            )
        }
    }

    @Test
    fun `a search without a filter or in the archive is no album`() {
        assertNull(SearchQuery("beach").rule())
        assertNull(SearchQuery("beach", Scope.SHARED).rule())
        assertNull(SearchQuery("beach", favourites = true, archived = true).rule())
    }
}
