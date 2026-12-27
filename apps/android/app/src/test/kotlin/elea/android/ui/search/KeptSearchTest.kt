package elea.android.ui.search

import elea.store.KeywordsMatch
import elea.store.Kind
import elea.store.LabelFilter
import elea.store.PhotoCollection
import elea.store.Scope
import elea.store.SearchQuery
import elea.store.Subject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import java.time.LocalDate

class KeptSearchTest {
    @Test
    fun `a search comes back with all of its filters`() {
        val labels = LabelFilter(stars = 3, keywords = listOf("Lake, \"big\"", "Zoo"), match = KeywordsMatch.ANY)
        val whole =
            SearchQuery(
                "dog",
                Scope.SHARED,
                Kind.VIDEO,
                favourites = true,
                archived = true,
                Subject(7L, listOf("p", "q"), PhotoCollection.RECENTLY_ADDED, labels = labels),
                LocalDate.of(1969, 7, 20),
                LocalDate.of(2024, 5, 1),
            )
        val unrated = SearchQuery("", subject = Subject(labels = LabelFilter(unrated = true)))
        for (query in listOf(whole, unrated, SearchQuery(""))) {
            assertEquals(KeptSearch("anna", 240, query), KeptSearch.of(KeptSearch("anna", 240, query).save()))
            assertEquals(query, KeptSearch.of(KeptSearch("anna", 240, query).save())?.query)
        }
    }

    @Test
    fun `what an earlier version kept is let go`() {
        val before = listOf("anna", "dog", 120, "all", null, false, false, null, null, null, null)
        assertNull(KeptSearch.of(before))
        assertNull(KeptSearch.of(before + listOf("p", "q", "r", "s")))
    }

    @Test
    fun `a filter of a later version is not left out silently`() {
        val known = """{"user":"anna","wanted":120,"text":"dog""""
        assertEquals(KeptSearch("anna", 120, SearchQuery("dog")), KeptSearch.of("$known}"))
        for (later in listOf(""""colour":"red"""", """"scope":"ALBUMS"""", """"stars":"many"""")) {
            assertNull(later, KeptSearch.of("$known,$later}"))
        }
        assertNull(KeptSearch.of("dog"))
    }
}
