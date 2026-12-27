package elea.android.ui.search

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import elea.core.ApiException
import elea.store.Found
import elea.store.FoundRow
import elea.store.LabelFilter
import elea.store.PictureSearch
import elea.store.SearchPage
import elea.store.SearchQuery
import elea.store.Timeline
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.launch

/** Why there are no results, or no more of them. */
internal enum class SearchFailure {
    /** The server cannot be reached. */
    OFFLINE,

    /** An admin has not turned the search on. */
    DISABLED,

    /** The server still gets ready for it. */
    NOT_READY,

    /** The part of the server that searches is out of order. */
    UNAVAILABLE,

    /** The server is from before searches by stars and keywords. */
    TOO_OLD,

    /** The server, or something in its place, answers but not as it should. */
    SERVER,
}

/** Why a search for [query] failed. */
private fun ApiException.failure(query: SearchQuery): SearchFailure =
    when (this) {
        is ApiException.Unreachable -> {
            SearchFailure.OFFLINE
        }

        is ApiException.Refused -> {
            when (code) {
                "search_disabled" -> SearchFailure.DISABLED

                "search_not_ready" -> SearchFailure.NOT_READY

                "search_unavailable" -> SearchFailure.UNAVAILABLE

                // The filters are not offered then, but may still be set from when the server was newer.
                "invalid_request" if query.subject.labels != LabelFilter() -> SearchFailure.TOO_OLD

                else -> SearchFailure.SERVER
            }
        }

        is ApiException.Unexpected -> {
            SearchFailure.SERVER
        }
    }

/** Where a search gets its results: what the server finds, and what the store has of it. */
internal interface SearchSource {
    suspend fun search(
        query: SearchQuery,
        offset: Int,
        limit: Int,
    ): SearchPage

    fun found(
        ids: List<String>,
        query: SearchQuery,
    ): Flow<Found>

    /** What the filters of a [query] without a text leave, which the store knows by itself. */
    fun matching(query: SearchQuery): Flow<Timeline>

    /** Brings the store up to date. */
    suspend fun refresh()
}

/** The results of one search at a time, page by page; to be used from the thread that [scope] runs on. */
@Stable
internal class Results(
    private val scope: CoroutineScope,
    private val source: SearchSource,
) {
    /** What was searched for; null before the first search. */
    var query: SearchQuery? by mutableStateOf(null)
        private set

    /** How many there are in all, as far as the server or, without a text, the store knows; null until it has answered. */
    var total: Int? by mutableStateOf(null)
        private set

    /** What the store has of the results that have arrived; null until there are any. */
    var found: Found? by mutableStateOf(null)
        private set
    var loading by mutableStateOf(false)
        private set
    var failure: SearchFailure? by mutableStateOf(null)
        private set

    /** The rows of text by which some of those [found] were, by their keys. */
    var rows: Map<Long, List<FoundRow>> by mutableStateOf(emptyMap())
        private set

    /** Whether the server looked at more than texts. */
    var pictures: PictureSearch by mutableStateOf(PictureSearch.SEARCHED)
        private set

    /** The ids that have arrived from the server, the best first. */
    private var ids: List<String> by mutableStateOf(emptyList())

    /** The rows of [ids] that were found by some. */
    private var texts: Map<String, List<FoundRow>> = emptyMap()

    /** How many have arrived or were asked for last. */
    var wanted = 0
        private set

    /** Whether the server finds them; the store alone has all it knows at once. */
    private val isByText: Boolean get() = query?.text?.isNotBlank() == true

    val hasMore: Boolean get() = isByText && ids.size < (total ?: 0)

    /** How many of those that arrived a change on this phone has since taken out. */
    private var gone by mutableIntStateOf(0)

    /** How many there are in all without those that are [gone]. */
    val count: Int? get() = total?.let { it - gone }

    private var asking: Job? = null
    private var looking: Job? = null

    /** Searches for [next] and forgets the search before it, whose answer no longer counts. */
    fun search(
        next: SearchQuery,
        /** How many results to ask for at once. */
        wanted: Int = 0,
    ) {
        clear()
        query = next
        if (isByText) ask(next, NONE, wanted.coerceAtLeast(PAGE)) else follow(next)
    }

    private fun follow(filters: SearchQuery) {
        looking =
            scope.launch {
                source.matching(filters).collect {
                    total = it.size
                    found = Found(it, unknown = 0)
                }
            }
    }

    /** Back to before the first search. */
    fun clear() {
        asking?.cancel()
        looking?.cancel()
        query = null
        total = null
        found = null
        gone = 0
        failure = null
        loading = false
        ids = emptyList()
        texts = emptyMap()
        rows = emptyMap()
        pictures = PictureSearch.SEARCHED
    }

    /** Asks for the results after those that have arrived, unless that is under way or has just failed. */
    fun more() {
        if (hasMore && !loading && failure == null) query?.let { ask(it, arrived(), ids.size + PAGE) }
    }

    /** Asks again for what could not be had. */
    fun retry() {
        if (failure != null) query?.let { ask(it, arrived(), wanted) }
    }

    /** Asks the server again for all that have arrived, which stay until the answer is there. */
    suspend fun reload() {
        val query = query?.takeIf { isByText } ?: return
        ask(query, NONE, ids.size.coerceAtLeast(PAGE)).join()
    }

    private fun arrived() = SearchPage(ids, total ?: 0, texts, pictures)

    private fun ask(
        query: SearchQuery,
        known: SearchPage,
        wanted: Int,
    ): Job {
        asking?.cancel()
        this.wanted = wanted
        failure = null
        loading = true
        return scope
            .launch {
                try {
                    val arrived = gather(query, known, wanted)
                    total = arrived.total
                    pictures = arrived.pictures
                    if (arrived.ids != ids || arrived.texts != texts || found == null) show(query, arrived)
                } catch (e: ApiException) {
                    // What it asked for may no longer be wanted.
                    ensureActive()
                    failure = e.failure(query)
                }
                loading = false
            }.also { asking = it }
    }

    /**
     * Asks for results after the [known] ones until there are [wanted], and how many there are in all. Each page begins
     * with the last one known: when another stands there, the library has changed meanwhile and all are asked for again.
     */
    private suspend fun gather(
        query: SearchQuery,
        known: SearchPage,
        wanted: Int,
    ): SearchPage {
        var (ids, texts) = known.ids to known.texts
        var tries = TRIES
        while (true) {
            val offset = (ids.size - 1).coerceAtLeast(0)
            val page = source.search(query, offset, (wanted - offset).coerceIn(1, LARGEST_PAGE))
            if (ids.isNotEmpty() && page.ids.firstOrNull() != ids.last() && tries > 0) {
                tries -= 1
                ids = emptyList()
                texts = emptyMap()
                continue
            }
            val all = (ids + page.ids).distinct()
            texts = texts + page.texts
            val isEnough = all.size >= wanted || all.size >= page.total
            // Nothing new although there should be: what is there is all there is.
            if (isEnough || all.size == ids.size) {
                val total = if (isEnough) maxOf(page.total, all.size) else all.size
                return SearchPage(all, total, texts, page.pictures)
            }
            ids = all
        }
    }

    private fun show(
        query: SearchQuery,
        arrived: SearchPage,
    ) {
        ids = arrived.ids
        texts = arrived.texts
        looking?.cancel()
        looking =
            scope.launch {
                var synced = false
                source.found(arrived.ids, query).collect {
                    found = it
                    rows = it.timeline.rowsOf(arrived)
                    gone = arrived.ids.size - it.timeline.size - it.unknown
                    if (it.unknown > 0 && !synced) {
                        synced = true
                        launch { source.refresh() }
                    }
                }
            }
    }

    /** The rows by which the server found what this shows, whose order is the place among the results. */
    private fun Timeline.rowsOf(arrived: SearchPage): Map<Long, List<FoundRow>> {
        if (arrived.texts.isEmpty()) return emptyMap()
        return (0 until size)
            .mapNotNull { index ->
                arrived.texts[arrived.ids[-order(index).toInt()]]?.let { key(index) to it }
            }.toMap()
    }

    companion object {
        private val NONE = SearchPage(emptyList(), total = 0)

        /** How many results are asked for at a time. */
        const val PAGE = 100

        /** The most the server gives at a time. */
        private const val LARGEST_PAGE = 500

        /** How often to begin again while the library changes faster than the results arrive. */
        private const val TRIES = 3
    }
}
