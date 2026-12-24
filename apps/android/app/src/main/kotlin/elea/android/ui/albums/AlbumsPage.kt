package elea.android.ui.albums

import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.AlbumRoute
import elea.android.ui.AlbumsRoute
import elea.android.ui.Nav
import elea.android.ui.NewSmartAlbumRoute
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.FirstStep
import elea.android.ui.components.IconAction
import elea.android.ui.components.NameDialog
import elea.android.ui.components.Page
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.Absence
import elea.android.ui.photos.CoverImage
import elea.android.ui.photos.Empty
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Messages
import elea.android.ui.photos.Refreshing
import elea.android.ui.photos.StatusPill
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.wantCovers
import elea.store.Album
import elea.store.AlbumChange
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch

private val NoAlbums =
    Absence(R.drawable.lucide_square_library, R.string.albums_empty_title, R.string.albums_empty_text)

/** The tab with the user's albums. */
@Composable
fun AlbumsPage(
    albums: Albums,
    nav: Nav,
) {
    val library = albums.library
    val all by albums.all.collectAsStateWithLifecycle()
    val status by library.status.collectAsStateWithLifecycle()
    val grid = rememberLazyGridState()
    val empty = rememberScrollState()
    val isEmpty = all?.isEmpty() == true
    val labels = rememberLabels()
    val messages = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    var creates by rememberSaveable { mutableStateOf(false) }
    var asked by rememberSaveable { mutableStateOf<Pair<AlbumQuestion, String>?>(null) }
    LaunchedEffect(nav, grid) { nav.reselected.filter { it == AlbumsRoute }.collect { grid.animateScrollToItem(0) } }
    LaunchedEffect(albums, status.problem) { if (status.problem == null) albums.covers.retry() }

    Page(
        stringResource(R.string.albums),
        remember(isEmpty) { if (isEmpty) empty.pageScroll() else grid.pageScroll() },
        actions = {
            Box {
                var asks by remember { mutableStateOf(false) }
                IconAction(R.drawable.lucide_plus, stringResource(R.string.album_new)) { asks = true }
                DropdownMenu(asks, { asks = false }) {
                    MenuItem(R.drawable.lucide_square_plus, R.string.album_new) {
                        asks = false
                        creates = true
                    }
                    MenuItem(R.drawable.lucide_zap, R.string.smart_new) {
                        asks = false
                        nav.open(NewSmartAlbumRoute)
                    }
                }
            }
        },
    ) { covered ->
        Box(Modifier.fillMaxSize()) {
            // Reading them takes a moment too short for anything in their place.
            val shown = all
            Refreshing(library::refresh, covered) {
                if (isEmpty) {
                    val first = @Composable { FirstStep(stringResource(R.string.album_new)) { creates = true } }
                    Empty(NoAlbums, status, empty, covered, first) { scope.launch { library.refresh() } }
                } else if (shown != null) {
                    AlbumGrid(albums, shown, grid, labels, covered, nav) { question, album ->
                        asked = question to album.id
                    }
                }
            }
            val floats = Modifier.align(Alignment.BottomCenter).padding(covered)
            if (!shown.isNullOrEmpty()) StatusPill(status, size = null, labels, floats)
            Messages(library, messages, floats)
        }
    }

    if (creates) {
        NameDialog(
            stringResource(R.string.album_new),
            stringResource(R.string.album_create),
            onConfirm = { name ->
                creates = false
                scope.launch {
                    val made = AlbumChange.Create(name)
                    if (!library.change(listOf(made))) return@launch
                    // Its page would not find it before.
                    albums.all.first { all -> all.orEmpty().any { it.id == made.album } }
                    nav.open(AlbumRoute(made.album))
                }
            },
            onDismiss = { creates = false },
        )
    }
    asked?.let { (question, id) ->
        val album = all?.firstOrNull { it.id == id } ?: return@let
        AlbumDialog(
            question,
            album,
            library,
            onChange = {
                asked = null
                scope.launch { library.change(listOf(it)) }
            },
            onLeft = { asked = null },
            onDismiss = { asked = null },
        )
    }
}

@Composable
private fun AlbumGrid(
    albums: Albums,
    shown: List<Album>,
    grid: LazyGridState,
    labels: Labels,
    contentPadding: PaddingValues,
    nav: Nav,
    onAsk: (AlbumQuestion, Album) -> Unit,
) {
    LaunchedEffect(albums, grid, shown) {
        snapshotFlow {
            grid.layoutInfo.visibleItemsInfo.let { all -> all.map { it.index } to all.minOfOrNull { it.size.width } }
        }.collect { (visible, pixels) ->
            if (pixels == null) return@collect
            albums.covers.wantCovers(visible.mapNotNull { shown.getOrNull(it)?.cover }, pixels)
        }
    }
    // The grid holds on to its first album: at the top, a new one before it would stay out of sight.
    // Between composition and layout, so that no frame shows it otherwise.
    DisposableEffect(grid, shown) {
        if (grid.firstVisibleItemIndex == 0) grid.requestScrollToItem(0, grid.firstVisibleItemScrollOffset)
        onDispose {}
    }
    val direction = LocalLayoutDirection.current
    LazyVerticalGrid(
        GridCells.Adaptive(150.dp),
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
        items(shown, key = { it.id }) { album ->
            AlbumTile(albums, album, labels, nav, { onAsk(it, album) }, Modifier.animateItem())
        }
    }
}

@Composable
private fun AlbumTile(
    albums: Albums,
    album: Album,
    labels: Labels,
    nav: Nav,
    onAsk: (AlbumQuestion) -> Unit,
    modifier: Modifier = Modifier,
) {
    var asks by remember { mutableStateOf(false) }
    val open = { nav.open(AlbumRoute(album.id)) }
    Box(modifier) {
        Column(
            Modifier.clip(MaterialTheme.shapes.large).combinedClickable(
                onLongClickLabel = stringResource(R.string.album_actions),
                onLongClick = { asks = true },
                onClick = open,
            ),
        ) {
            val square = Modifier.fillMaxWidth().aspectRatio(1f).clip(MaterialTheme.shapes.large)
            val cover = album.cover
            if (cover == null) NoCover(square) else CoverImage(cover, albums.covers, square)
            Text(
                album.name,
                Modifier.padding(start = 4.dp, top = 8.dp, end = 4.dp),
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleMedium,
            )
            Column(Modifier.padding(start = 4.dp, end = 4.dp, bottom = 4.dp)) {
                (listOf(labels.count(R.plurals.timeline_count, album.count)) + labels.about(album)).forEach {
                    Text(
                        it,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                if (album.lacksCriteria) CriteriaGone()
            }
        }
        AlbumMenu(album, asks, onDismiss = { asks = false }, nav, open, onAsk)
    }
}

/** Says of a smart album that it may lack photos. */
@Composable
internal fun CriteriaGone() {
    Text(
        stringResource(R.string.smart_criteria_gone),
        color = MaterialTheme.colorScheme.error,
        style = MaterialTheme.typography.bodyMedium,
    )
}

/** What stands for an empty album. */
@Composable
private fun NoCover(modifier: Modifier) {
    Box(modifier.background(MaterialTheme.colorScheme.surfaceContainerHighest), Alignment.Center) {
        EleaIcon(R.drawable.lucide_images, null, size = 32.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}
