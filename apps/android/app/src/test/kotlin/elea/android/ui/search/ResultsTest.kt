package elea.android.ui.search

import elea.android.ui.photos.timelineOf
import elea.core.ApiException
import elea.store.Found
import elea.store.FoundIn
import elea.store.FoundPart
import elea.store.FoundRow
import elea.store.Kind
import elea.store.LabelFilter
import elea.store.PictureSearch
import elea.store.SearchPage
import elea.store.SearchQuery
import elea.store.Subject
import elea.store.Timeline
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.IOException
import java.time.LocalDate

@OptIn(ExperimentalCoroutinesApi::class)
class ResultsTest {
    /** A server with [matches] for every text, and a store that knows all but [unknown] and hides [gone]. */
    private class Source(
        matches: Int,
    ) : SearchSource {
        var matches: List<String> = (0 until matches).map(Int::toString)
        val unknown = MutableStateFlow(emptySet<String>())
        val gone = MutableStateFlow(emptySet<String>())
        val asked = ArrayList<Triple<String, Int, Int>>()
        var refreshes = 0
        var failure: ApiException? = null

        /** The texts by which some were found, by their ids. */
        var texts = emptyMap<String, List<FoundRow>>()
        var pictures = PictureSearch.SEARCHED

        /** Texts whose answer waits. */
        val held = HashMap<String, CompletableDeferred<Unit>>()

        /** Runs before each answer. */
        var meanwhile: () -> Unit = {}

        override suspend fun search(
            query: SearchQuery,
            offset: Int,
            limit: Int,
        ): SearchPage {
            asked += Triple(query.text, offset, limit)
            held[query.text]?.await()
            failure?.let { throw it }
            meanwhile()
            val ids = matches.drop(offset).take(limit).map { "${query.text}$it" }
            return SearchPage(ids, matches.size, texts.filterKeys { it in ids }, pictures)
        }

        override fun found(
            ids: List<String>,
            query: SearchQuery,
        ): Flow<Found> =
            combine(unknown, gone) { unknown, gone ->
                val shown = ids.filter { it !in unknown && it !in gone }
                val photos = shown.map { it.filter(Char::isDigit).toLong() to LocalDate.of(2024, 5, 1) }
                val ranks = IntArray(shown.size) { ids.indexOf(shown[it]) }
                Found(timelineOf(*photos.toTypedArray(), ranks = ranks), ids.count { it in unknown })
            }

        /** What the filters without a text leave. */
        val matching = MutableStateFlow(timelineOf(7L to LocalDate.of(2024, 5, 1), 3L to LocalDate.of(2023, 5, 1)))

        override fun matching(query: SearchQuery): Flow<Timeline> = matching

        override suspend fun refresh() {
            refreshes += 1
        }
    }

    private fun dog(text: String = "dog") = SearchQuery(text)

    private fun Results.keys() = found?.timeline?.let { all -> (0 until all.size).map(all::key) }

    private fun TestScope.results(source: SearchSource) = Results(backgroundScope, source)

    private fun row(text: String) = listOf(FoundRow(FoundIn.PHOTO, listOf(FoundPart(text, found = true))))

    private fun refused(code: String) = ApiException.Refused(409, code, emptyList(), null, "")

    @Test
    fun `shows the results in the order of the server, page by page`() =
        runTest {
            val source = Source(250)
            val results = results(source)
            results.search(dog())
            assertTrue(results.loading)
            runCurrent()
            assertEquals((0L until 100L).toList(), results.keys())
            assertEquals(250, results.count)
            assertTrue(results.hasMore)

            results.more()
            results.more()
            runCurrent()
            assertEquals(200, results.keys()?.size)
            results.more()
            runCurrent()
            assertEquals((0L until 250L).toList(), results.keys())
            assertFalse(results.hasMore)
            results.more()
            runCurrent()
            assertEquals(listOf(0 to 100, 99 to 101, 199 to 101), source.asked.map { it.second to it.third })
        }

    @Test
    fun `a slow answer does not count once there is a new text`() =
        runTest {
            val source = Source(3)
            val slow = CompletableDeferred<Unit>().also { source.held["dog"] = it }
            val results = results(source)
            results.search(dog())
            runCurrent()
            results.search(dog("cat"))
            runCurrent()
            assertEquals(3, results.keys()?.size)

            source.matches = emptyList()
            slow.complete(Unit)
            runCurrent()
            assertEquals("cat", results.query?.text)
            assertEquals(3, results.keys()?.size)
            assertFalse(results.loading)
        }

    @Test
    fun `a new search shows nothing of the one before`() =
        runTest {
            val source = Source(3)
            val results = results(source)
            results.search(dog())
            runCurrent()
            source.held["cat"] = CompletableDeferred()
            results.search(dog("cat"))
            assertNull(results.found)
            assertNull(results.count)
            results.clear()
            runCurrent()
            assertNull(results.query)
            assertFalse(results.loading)
        }

    @Test
    fun `begins again when the library changed between two pages`() =
        runTest {
            val source = Source(250)
            val results = results(source)
            results.search(dog())
            runCurrent()
            // Two better matches push the others down.
            source.matches = listOf("1000", "1001") + source.matches
            results.more()
            runCurrent()
            val keys = results.keys().orEmpty()
            assertEquals(listOf(1000L, 1001L) + (0L until 198L), keys)
            assertEquals(252, results.count)
        }

    @Test
    fun `finds out when results before the next page are gone`() =
        runTest {
            val source = Source(101)
            val results = results(source)
            results.search(dog())
            runCurrent()
            source.matches = source.matches.drop(1)
            results.more()
            runCurrent()
            assertEquals((1L until 101L).toList(), results.keys())
            assertFalse(results.hasMore)
        }

    @Test
    fun `ends although the library changes with every page`() =
        runTest {
            val source = Source(300)
            val results = results(source)
            results.search(dog())
            runCurrent()
            var added = 1000
            source.meanwhile = { source.matches = listOf("${added++}") + source.matches }
            results.more()
            runCurrent()
            assertFalse(results.loading)
            val keys = results.keys().orEmpty()
            assertEquals(keys.distinct(), keys)
            assertTrue(keys.size >= 200)
            assertTrue(source.asked.size < 10)
        }

    @Test
    fun `believes a server that has no more than it says`() =
        runTest {
            val source =
                object : SearchSource by Source(0) {
                    override suspend fun search(
                        query: SearchQuery,
                        offset: Int,
                        limit: Int,
                    ) = SearchPage(listOf("0", "1", "2").drop(offset), 50)
                }
            val results = results(source)
            results.search(dog())
            runCurrent()
            assertEquals(3, results.count)
            assertFalse(results.hasMore)
        }

    @Test
    fun `says how many the store does not have and asks for them once`() =
        runTest {
            val source = Source(5)
            source.unknown.value = setOf("dog1", "dog3")
            val results = results(source)
            results.search(dog())
            runCurrent()
            assertEquals(listOf(0L, 2L, 4L), results.keys())
            assertEquals(2, results.found?.unknown)
            assertEquals(5, results.count)
            assertEquals(1, source.refreshes)

            source.unknown.value = setOf("dog3")
            runCurrent()
            assertEquals(listOf(0L, 1L, 2L, 4L), results.keys())
            assertEquals(1, source.refreshes)
        }

    @Test
    fun `does not count what a change took out`() =
        runTest {
            val source = Source(150)
            val results = results(source)
            results.search(dog())
            runCurrent()
            source.gone.value = setOf("dog0", "dog7")
            runCurrent()
            assertEquals(98, results.keys()?.size)
            assertEquals(148, results.count)
        }

    @Test
    fun `tells every refusal apart`() =
        runTest {
            val failures =
                mapOf(
                    refused("search_disabled") to SearchFailure.DISABLED,
                    refused("search_not_ready") to SearchFailure.NOT_READY,
                    refused("search_unavailable") to SearchFailure.UNAVAILABLE,
                    refused("internal") to SearchFailure.SERVER,
                    ApiException.Unexpected(502) to SearchFailure.SERVER,
                    ApiException.Unreachable(IOException()) to SearchFailure.OFFLINE,
                )
            failures.forEach { (error, failure) ->
                val source = Source(1).apply { this.failure = error }
                val results = results(source)
                results.search(dog())
                runCurrent()
                assertEquals(failure, results.failure)
                assertNull(results.found)
                assertFalse(results.loading)

                source.failure = null
                results.retry()
                runCurrent()
                assertNull(results.failure)
                assertEquals(listOf(0L), results.keys())
            }
        }

    @Test
    fun `says that the server is too old where it refuses stars or keywords, and only there`() =
        runTest {
            val stars = Subject(labels = LabelFilter(stars = 3))
            val keywords = Subject(labels = LabelFilter(keywords = listOf("Alps")))
            val expected =
                mapOf(
                    dog().copy(subject = stars) to SearchFailure.TOO_OLD,
                    dog().copy(subject = keywords) to SearchFailure.TOO_OLD,
                    dog() to SearchFailure.SERVER,
                )
            expected.forEach { (query, failure) ->
                val results = results(Source(1).apply { this.failure = refused("invalid_request") })
                results.search(query)
                runCurrent()
                assertEquals(failure, results.failure)
            }

            val results = results(Source(1).apply { failure = refused("search_disabled") })
            results.search(dog().copy(subject = stars))
            runCurrent()
            assertEquals(SearchFailure.DISABLED, results.failure)
        }

    @Test
    fun `keeps what it has when the connection breaks off, and goes on from there`() =
        runTest {
            val source = Source(150)
            val results = results(source)
            results.search(dog())
            runCurrent()
            source.failure = ApiException.Unreachable(IOException())
            results.more()
            runCurrent()
            assertEquals(SearchFailure.OFFLINE, results.failure)
            assertEquals(100, results.keys()?.size)
            // Scrolling on must not ask over and over.
            results.more()
            runCurrent()
            assertEquals(2, source.asked.size)

            source.failure = null
            results.retry()
            runCurrent()
            assertEquals(150, results.keys()?.size)
        }

    @Test
    fun `asks for as many as it had before the process ended, also after a failure`() =
        runTest {
            val source = Source(1000)
            source.failure = ApiException.Unreachable(IOException())
            val results = results(source)
            results.search(dog(), wanted = 700)
            runCurrent()
            assertEquals(700, results.wanted)
            source.failure = null
            results.retry()
            runCurrent()
            assertEquals(700, results.keys()?.size)
            assertEquals(listOf(0 to 500, 0 to 500, 499 to 201), source.asked.map { it.second to it.third })
        }

    @Test
    fun `reloads what it shows without taking it away meanwhile`() =
        runTest {
            val source = Source(3)
            val results = results(source)
            results.search(dog())
            runCurrent()
            source.matches = listOf("2", "0")
            val held = CompletableDeferred<Unit>().also { source.held["dog"] = it }
            val reloading = backgroundScope.launch { results.reload() }
            runCurrent()
            assertEquals(3, results.keys()?.size)
            held.complete(Unit)
            runCurrent()
            assertTrue(reloading.isCompleted)
            assertEquals(listOf(2L, 0L), results.keys())
        }

    @Test
    fun `filters without a text show what the store has and follow it, without the server`() =
        runTest {
            val source = Source(5)
            source.failure = ApiException.Unreachable(IOException())
            val results = results(source)
            results.search(SearchQuery(" ", kind = Kind.VIDEO))
            assertFalse(results.loading)
            runCurrent()
            assertEquals(listOf(7L, 3L), results.keys())
            assertEquals(2, results.count)
            assertFalse(results.hasMore)

            results.more()
            results.retry()
            results.reload()
            source.matching.value = timelineOf(7L to LocalDate.of(2024, 5, 1))
            runCurrent()
            assertEquals(listOf(7L), results.keys())
            assertEquals(1, results.count)
            assertNull(results.failure)
            assertEquals(0, source.asked.size)
        }

    @Test
    fun `what the store has no longer counts once there is a text, and the other way round`() =
        runTest {
            val source = Source(150)
            val results = results(source)
            val videos = SearchQuery("", kind = Kind.VIDEO)
            results.search(videos)
            runCurrent()
            results.search(dog())
            assertNull(results.found)
            runCurrent()
            source.matching.value = timelineOf()
            runCurrent()
            assertEquals(150, results.count)

            source.held["dog"] = CompletableDeferred()
            results.more()
            results.search(videos)
            runCurrent()
            assertEquals(0, results.count)
            assertFalse(results.loading)
        }

    @Test
    fun `nothing found is an answer`() =
        runTest {
            val results = results(Source(0))
            results.search(dog())
            runCurrent()
            assertEquals(0, results.count)
            assertEquals(emptyList<Long>(), results.keys())
            assertFalse(results.hasMore)
        }

    @Test
    fun `says by which text each was found, also on later pages and when some are missing`() =
        runTest {
            val source = Source(150)
            source.texts = mapOf("dog0" to row("a"), "dog2" to row("b"), "dog120" to row("c"))
            source.gone.value = setOf("dog1")
            source.unknown.value = setOf("dog0")
            val results = results(source)
            results.search(dog())
            runCurrent()
            assertEquals(mapOf(2L to row("b")), results.rows)

            source.unknown.value = emptySet()
            results.more()
            runCurrent()
            assertEquals(mapOf(0L to row("a"), 2L to row("b"), 120L to row("c")), results.rows)
        }

    @Test
    fun `another text in the same photo is news, and none is left of the search before`() =
        runTest {
            val source = Source(2)
            source.texts = mapOf("dog1" to row("old"))
            source.pictures = PictureSearch.DISABLED
            val results = results(source)
            results.search(dog())
            runCurrent()
            assertEquals(PictureSearch.DISABLED, results.pictures)

            source.texts = mapOf("dog1" to row("new"))
            source.pictures = PictureSearch.SEARCHED
            backgroundScope.launch { results.reload() }
            runCurrent()
            assertEquals(mapOf(1L to row("new")), results.rows)
            assertEquals(PictureSearch.SEARCHED, results.pictures)

            results.search(dog("cat"))
            assertEquals(emptyMap<Long, List<FoundRow>>(), results.rows)
            runCurrent()
            assertEquals(emptyMap<Long, List<FoundRow>>(), results.rows)
        }

    @Test
    fun `still knows how many there are when it asks again after a reload that failed`() =
        runTest {
            val source = Source(150)
            val results = results(source)
            results.search(dog())
            runCurrent()
            source.failure = ApiException.Unreachable(IOException())
            backgroundScope.launch { results.reload() }
            runCurrent()
            source.failure = null
            results.retry()
            runCurrent()
            assertEquals(150, results.count)
            assertTrue(results.hasMore)
        }
}
