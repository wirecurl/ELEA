package elea.android.ui.search

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.PhotoSource
import elea.android.ui.photos.thumbnails
import elea.store.FoundRow
import elea.store.Library
import elea.store.Scope
import elea.store.SearchQuery
import elea.store.Subject
import elea.store.Timeline
import elea.store.TimelineView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

private class LibrarySource(
    private val library: Library,
) : SearchSource {
    override suspend fun search(
        query: SearchQuery,
        offset: Int,
        limit: Int,
    ) = library.search(query, offset, limit)

    override fun found(
        ids: List<String>,
        query: SearchQuery,
    ) = library.found(ids, query)

    override fun matching(query: SearchQuery) = library.matching(query)

    override suspend fun refresh() = library.refresh()
}

/** The search in a [library]: what was asked for and what was found, which outlasts a rotation and other tabs. */
@Stable
internal class Search(
    val library: Library,
) : RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    val results = Results(work, LibrarySource(library))

    /** What to search for: a text, filters or both. */
    var query by mutableStateOf(SearchQuery(text = ""))
        private set

    override fun onRetained() {
        work.launch {
            // Something works again, so the search may as well.
            library.status
                .map { it.problem }
                .distinctUntilChanged()
                .drop(1)
                .collect { if (it == null) results.retry() }
        }
    }

    fun ask(next: SearchQuery) {
        if (next == query) return results.retry()
        query = next
        if (next.asksNothing) results.clear() else results.search(next)
    }

    /** What to keep for when the process ends. */
    fun save(): String = KeptSearch(library.userId, results.wanted, query).save()

    /** Searches again for what [save] kept, unless this is still the same search or another user's. */
    fun restore(saved: Any) {
        val kept = KeptSearch.of(saved) ?: return
        if (query != SearchQuery(text = "") || kept.user != library.userId) return
        query = kept.query
        if (!query.asksNothing) results.search(query, kept.wanted)
    }

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

private val SearchQuery.asksNothing: Boolean get() = text.isBlank() && this == SearchQuery(text)

@Composable
internal fun rememberSearch(library: Library): Search {
    val search = retain(library) { Search(library) }
    val saver = Saver<Search, Any>(save = { it.save() }, restore = { search.apply { restore(it) } })
    return rememberSaveable(search, saver = saver) { search }
}

/** The photos and videos a [search] found, with images that are in memory while its page is open. */
@Stable
internal class FoundPhotos(
    context: Context,
    private val search: Search,
) : PhotoSource,
    RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    override val library: Library get() = search.library
    override val view: TimelineView get() = search.query.view
    override val scope: Scope get() = search.query.scope
    override val subject: Subject get() = search.query.subject
    override val images: ImageLoader<Bitmap> = thumbnails(context, library, work)
    override val timeline: Timeline? get() = search.results.found?.timeline
    override val marksShared: Boolean get() = scope != Scope.SHARED
    override val find: String? get() = search.query.text.takeIf { it.isNotBlank() }
    override val rows: Map<Long, List<FoundRow>> get() = search.results.rows

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}
