package elea.android.ui.collections

import android.graphics.Bitmap
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.CollectionRoute
import elea.android.ui.Nav
import elea.android.ui.components.Page
import elea.android.ui.components.PageScroll
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.AboutCover
import elea.android.ui.photos.Absence
import elea.android.ui.photos.CoverTile
import elea.android.ui.photos.Empty
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.Labels
import elea.android.ui.photos.LeftOutFilter
import elea.android.ui.photos.Messages
import elea.android.ui.photos.PhotosPage
import elea.android.ui.photos.Refreshing
import elea.android.ui.photos.ShownLibraries
import elea.android.ui.photos.Statement
import elea.android.ui.photos.StatusPill
import elea.android.ui.photos.rememberCovers
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.rememberPhotos
import elea.android.ui.photos.rememberPhotosState
import elea.android.ui.photos.viewer.isLate
import elea.android.ui.photos.wantCovers
import elea.store.CollectionSummary
import elea.store.Library
import elea.store.PhotoCollection
import elea.store.Subject
import elea.store.TimelineView
import kotlinx.coroutines.launch

private val NoneYet =
    Absence(R.drawable.lucide_gallery_vertical_end, R.string.collections_empty_title, R.string.collections_empty_text)

/** What photos and videos gather in by themselves. Those without any are not there. */
@Composable
internal fun CollectionsPage(
    library: Library,
    libraries: ShownLibraries,
    nav: Nav,
) {
    val scope = libraries.scope
    val collections by remember(library, scope) { library.collections(scope) }.collectAsStateWithLifecycle(null)
    val status by library.status.collectAsStateWithLifecycle()
    val progress = rememberProgress(library, scope, online = status.problem == null)
    val covers = rememberCovers(library)
    val messages = remember { SnackbarHostState() }
    val grid = rememberLazyGridState()
    val empty = rememberScrollState()
    val labels = rememberLabels()
    val work = rememberCoroutineScope()
    LaunchedEffect(covers, status.problem) { if (status.problem == null) covers.retry() }

    val read = collections
    val shown = read?.all
    val groups = shown?.let { inGroups(it, mayGrow = progress is Progress.Told && progress.isUnfinished) }
    val isEmpty = read != null && groups.isNullOrEmpty()
    Page(
        stringResource(R.string.collections),
        remember(isEmpty) { if (isEmpty) PageScroll { empty.value } else grid.pageScroll() },
        onBack = nav::back,
        actions = { LeftOutFilter(libraries) },
    ) { covered ->
        Box(Modifier.fillMaxSize()) {
            Refreshing(library::refresh, covered) {
                when {
                    read == null -> {
                        if (isLate(true)) Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() }
                    }

                    shown == null && read.isTold == false -> {
                        Statement(
                            NoneYet.icon,
                            R.string.collections_untold_title,
                            R.string.collections_untold_text,
                            empty,
                            covered,
                        )
                    }

                    shown == null && status.problem == null -> {
                        GettingThere(empty, covered)
                    }

                    groups.isNullOrEmpty() -> {
                        val complete = shown != null && read.complete
                        Empty(NoneYet, status.copy(complete = complete), empty, covered) {
                            work.launch { library.refresh() }
                        }
                    }

                    else -> {
                        CollectionGrid(groups, progress.notes(labels), covers, grid, labels, covered) {
                            nav.open(CollectionRoute(it.key))
                        }
                    }
                }
            }
            val floats = Modifier.align(Alignment.BottomCenter).padding(covered)
            if (read != null && !isEmpty) {
                StatusPill(status.copy(complete = read.complete), size = null, labels, floats)
            }
            Messages(library, messages, floats)
        }
    }
}

/** Says that the phone does not know yet what belongs to the collections. */
@Composable
private fun GettingThere(
    scroll: ScrollState,
    contentPadding: PaddingValues,
) = Statement(null, R.string.collections_loading_title, R.string.collections_loading_text, scroll, contentPadding)

/** The collections in their [groups], with [notes] on how far that of the contents is. */
@Composable
private fun CollectionGrid(
    groups: List<Pair<CollectionGroup, List<CollectionSummary>>>,
    notes: List<String>,
    covers: ImageLoader<Bitmap>,
    grid: LazyGridState,
    labels: Labels,
    contentPadding: PaddingValues,
    onOpen: (PhotoCollection) -> Unit,
) {
    LaunchedEffect(covers, grid, groups) {
        val byCollection = groups.flatMap { it.second }.associate { it.collection to it.cover }
        snapshotFlow {
            val tiles = grid.layoutInfo.visibleItemsInfo.filter { it.key in byCollection }
            tiles.map { it.key } to tiles.minOfOrNull { it.size.width }
        }.collect { (visible, pixels) ->
            if (pixels != null) covers.wantCovers(visible.mapNotNull { byCollection[it] }, pixels)
        }
    }
    val direction = LocalLayoutDirection.current
    // Letters larger than this need fewer tiles in a line, or they cut the names off.
    val tile = 150.dp * (LocalDensity.current.fontScale / 1.5f).coerceAtLeast(1f)
    LazyVerticalGrid(
        GridCells.Adaptive(tile),
        Modifier.fillMaxSize(),
        grid,
        PaddingValues(
            start = contentPadding.calculateStartPadding(direction) + 20.dp,
            top = contentPadding.calculateTopPadding(),
            end = contentPadding.calculateEndPadding(direction) + 20.dp,
            bottom = contentPadding.calculateBottomPadding(),
        ),
        verticalArrangement = Arrangement.spacedBy(20.dp),
        horizontalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        for ((group, collections) in groups) {
            item(group, { GridItemSpan(maxLineSpan) }) {
                Column(Modifier.padding(start = 4.dp, top = 8.dp, end = 4.dp), Arrangement.spacedBy(4.dp)) {
                    Text(
                        stringResource(group.label),
                        Modifier.semantics { heading() },
                        style = MaterialTheme.typography.titleLarge,
                    )
                    if (group == CollectionGroup.CONTENT) notes.forEach { AboutCollections(it) }
                }
            }
            items(collections, key = { it.collection }) { (collection, count, cover) ->
                CoverTile(
                    cover,
                    covers,
                    stringResource(collection.label),
                    Modifier.animateItem().clip(MaterialTheme.shapes.large).clickable { onOpen(collection) },
                ) { AboutCover(labels.count(R.plurals.timeline_count, count)) }
            }
        }
    }
}

@Composable
private fun AboutCollections(text: String) =
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)

/** The photos and videos of one collection. */
@Composable
internal fun PhotoCollectionPage(
    library: Library,
    libraries: ShownLibraries,
    route: CollectionRoute,
    onBack: () -> Unit,
) {
    val collection = PhotoCollection.entries.first { it.key == route.key }
    val photos =
        rememberPhotos(library, TimelineView.LIBRARY, libraries.scope, Subject(collection = collection))
    val state = rememberPhotosState()
    val labels = rememberLabels()
    val isKnown by library.knowsCollections.collectAsStateWithLifecycle(null)
    val hasEverything by library.hasEverything.collectAsStateWithLifecycle(null)
    val status by library.status.collectAsStateWithLifecycle()
    val progress =
        rememberProgress(library, libraries.scope, online = status.problem == null, isWanted = collection.isRecognised)
    val note = progress.noteOf(collection, labels)
    val count = photos.timeline?.size
    val instead: (@Composable (PaddingValues) -> Unit)? =
        when {
            isKnown == false -> {
                { covered -> GettingThere(state.empty, covered) }
            }

            count == 0 -> {
                { covered -> InsteadOfPhotos(blankOf(collection, hasEverything, progress), note, state.empty, covered) }
            }

            else -> {
                null
            }
        }
    PhotosPage(
        photos,
        stringResource(collection.label),
        state,
        onBack,
        actions = { LeftOutFilter(libraries) },
        header = {
            if (count != null && instead == null) {
                Column(
                    Modifier
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
                        .padding(start = 20.dp, end = 20.dp, bottom = 12.dp),
                    Arrangement.spacedBy(4.dp),
                ) {
                    AboutCollections(labels.count(R.plurals.timeline_count, count))
                    note?.let { AboutCollections(it) }
                }
            }
        },
        instead = instead,
    )
}

/** Says why there are no photos; the [note] tells how many were looked at, and without one the phone is offline. */
@Composable
private fun InsteadOfPhotos(
    blank: Blank,
    note: String?,
    scroll: ScrollState,
    contentPadding: PaddingValues,
) = when (blank) {
    Blank.FETCHING -> {
        GettingThere(scroll, contentPadding)
    }

    Blank.ASKING -> {
        if (isLate(true)) Box(Modifier.fillMaxSize(), Alignment.Center) { CircularProgressIndicator() } else Unit
    }

    Blank.SO_FAR -> {
        Statement(
            NoneYet.icon,
            R.string.collection_unfinished_title,
            note ?: stringResource(R.string.sync_offline_text),
            scroll,
            contentPadding,
        )
    }

    Blank.EMPTY -> {
        Statement(NoneYet.icon, R.string.collection_empty_title, R.string.collection_empty_text, scroll, contentPadding)
    }
}
