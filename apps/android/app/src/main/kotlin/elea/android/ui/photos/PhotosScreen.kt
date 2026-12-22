package elea.android.ui.photos

import android.content.Context
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.photos.viewer.Viewer
import elea.android.ui.photos.viewer.ViewerState
import elea.store.Change
import elea.store.Library
import elea.store.RefusedChange
import elea.store.SyncStatus
import elea.store.Timeline
import elea.store.TimelineView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import java.time.YearMonth

/** What the bars that float over a [PhotosScreen] need to know of it. */
@Stable
public class PhotosState internal constructor(
    internal val grid: GridState,
    internal val selection: Selection,
    internal val viewer: ViewerState,
) {
    /** A photo is open and covers everything; bars around the photos hide. */
    public val viewing: Boolean get() = viewer.key != null

    /** Photos are picked, and a bar of their own takes the place of others at the bottom. */
    public val selecting: Boolean get() = !selection.isEmpty

    /** The month at the top. */
    public val month: YearMonth?
        get() = grid.month?.let { grid.timeline?.months?.getOrNull(it) }?.month

    public val isAtTop: Boolean get() = !grid.canScrollBackward

    public val isScrolling: Boolean get() = grid.isScrollInProgress

    public suspend fun scrollToTop(): Unit = grid.scrollToTop()
}

@Composable
public fun rememberPhotosState(): PhotosState {
    val grid = rememberSaveable(saver = GridState.Saver) { GridState() }
    val selection = rememberSaveable(saver = Selection.Saver) { Selection() }
    val viewer = rememberSaveable(saver = ViewerState.Saver) { ViewerState() }
    return remember(grid, selection, viewer) { PhotosState(grid, selection, viewer) }
}

/** What outlasts a rotation: the timeline and the images in memory. */
private class Shown(
    context: Context,
    private val library: Library,
    private val view: TimelineView,
) : RetainObserver {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    val images = thumbnails(context, library, scope)
    var timeline: Timeline? by mutableStateOf(null)
        private set

    override fun onRetained() {
        scope.launch { library.timeline(view).collect { timeline = it } }
    }

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = scope.cancel()

    override fun onUnused() = scope.cancel()
}

/**
 * The photos and videos of [view], month by month, in what [library] keeps on the phone. They run from edge to edge;
 * [contentPadding] is what floats over them.
 */
@Composable
public fun PhotosScreen(
    library: Library,
    modifier: Modifier = Modifier,
    view: TimelineView = TimelineView.LIBRARY,
    state: PhotosState = rememberPhotosState(),
    contentPadding: PaddingValues = PaddingValues(),
) {
    val context = LocalContext.current.applicationContext
    val shown = retain(library, view) { Shown(context, library, view) }
    val grid = state.grid
    val selection = state.selection
    val status by library.status.collectAsState()
    val labels = rememberLabels()
    val scope = rememberCoroutineScope()

    // The timeline that outlasted a rotation is there in the first frame.
    if (grid.timeline == null) shown.timeline?.let { grid.place(it) }
    LaunchedEffect(grid, shown) {
        snapshotFlow { shown.timeline }.filterNotNull().collectLatest {
            selection.retain(it)
            grid.show(it)
            shown.images.retry()
        }
    }
    LaunchedEffect(shown, status.problem) { if (status.problem == null) shown.images.retry() }

    val viewer = state.viewer
    val open: (Long) -> Unit = { key ->
        val timeline = grid.timeline
        val index = timeline?.indexOf(key) ?: -1
        if (timeline != null && index >= 0) scope.launch { viewer.open(timeline, index) }
    }

    Box(modifier.fillMaxSize()) {
        Timeline(library, view, state, shown, status, labels, open, contentPadding)
        val timeline = grid.timeline
        if (timeline != null && state.viewing) {
            Viewer(
                viewer,
                grid,
                timeline,
                view,
                library,
                shown.images,
                labels,
                online = status.problem == null,
                onChange = { change, key -> scope.launch { library.change(change, longArrayOf(key)) } },
            )
        }
        Refusals(library, Modifier.align(Alignment.BottomCenter).padding(contentPadding).padding(bottom = 64.dp))
    }
}

/** The grid with what floats over it. */
@Composable
private fun Timeline(
    library: Library,
    view: TimelineView,
    state: PhotosState,
    shown: Shown,
    status: SyncStatus,
    labels: Labels,
    onOpen: (Long) -> Unit,
    contentPadding: PaddingValues,
) {
    val grid = state.grid
    val scope = rememberCoroutineScope()
    // A screen reader must not wander through what the viewer covers.
    Box(Modifier.fillMaxSize().then(if (state.viewing) Modifier.clearAndSetSemantics {} else Modifier)) {
        val timeline = grid.timeline
        val empty = timeline != null && timeline.size == 0
        Refreshing(library, contentPadding) {
            if (empty) {
                EmptyTimeline(view, status, Modifier.padding(contentPadding)) { scope.launch { library.refresh() } }
            } else {
                PhotoGrid(
                    grid,
                    shown.images,
                    state.selection,
                    labels,
                    absent = { state.viewer.key },
                    onOpen,
                    Modifier.fillMaxSize(),
                    contentPadding,
                )
            }
        }
        if (timeline != null && !empty) {
            Scrubber(grid, labels, Modifier.align(Alignment.TopEnd).padding(contentPadding))
            StatusPill(
                status,
                timeline.size,
                labels,
                Modifier.align(Alignment.TopCenter).padding(contentPadding).padding(8.dp),
            )
        }
        Selected(state, view, labels) { change, keys -> scope.launch { library.change(change, keys) } }
    }
}

@Composable
private fun Refreshing(
    library: Library,
    contentPadding: PaddingValues,
    content: @Composable () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val pull = rememberPullToRefreshState()
    var refreshing by remember { mutableStateOf(false) }
    PullToRefreshBox(
        isRefreshing = refreshing,
        onRefresh = {
            refreshing = true
            scope.launch {
                try {
                    library.refresh()
                } finally {
                    refreshing = false
                }
            }
        },
        state = pull,
        indicator = {
            PullToRefreshDefaults.Indicator(
                state = pull,
                isRefreshing = refreshing,
                modifier = Modifier.align(Alignment.TopCenter).padding(top = contentPadding.calculateTopPadding()),
            )
        },
    ) { content() }
}

/** The bar for picked photos, and the question before they go to the trash. */
@Composable
private fun BoxScope.Selected(
    state: PhotosState,
    view: TimelineView,
    labels: Labels,
    onChange: (Change, LongArray) -> Unit,
) {
    val selection = state.selection
    val timeline = state.grid.timeline
    val keys = selection.keys
    val picked = remember(timeline, keys) { timeline?.let { all -> pickedOf(all) { all.key(it) in keys } } }
    var trashing by remember { mutableStateOf(false) }
    val change = { change: Change ->
        onChange(change, keys.toLongArray())
        selection.clear()
    }

    BackHandler(enabled = picked != null) { selection.clear() }
    // Keeps its last text while it leaves.
    var last by remember { mutableStateOf(picked) }
    if (picked != null) last = picked
    AnimatedVisibility(
        visible = picked != null,
        modifier =
            Modifier
                .align(Alignment.BottomCenter)
                .windowInsetsPadding(WindowInsets.safeDrawing)
                .padding(8.dp)
                .widthIn(max = 480.dp),
        enter = fadeIn() + slideInVertically { it / 2 },
        exit = fadeOut() + slideOutVertically { it / 2 },
    ) {
        last?.let { shown ->
            SelectionBar(shown, view, labels, onClear = selection::clear, onChange = {
                if (it == Change.TRASH) trashing = true else change(it)
            })
        }
    }
    if (trashing && picked != null) {
        TrashDialog(
            picked,
            labels,
            onConfirm = {
                trashing = false
                change(Change.TRASH)
            },
            onDismiss = { trashing = false },
        )
    }
}

/** Says when the server refused a change, which was undone. */
@Composable
private fun Refusals(
    library: Library,
    modifier: Modifier = Modifier,
) {
    val host = remember { SnackbarHostState() }
    val resources = LocalResources.current
    LaunchedEffect(library, resources) {
        library.refused.collect { host.showSnackbar(resources.getString(it.text)) }
    }
    SnackbarHost(host, modifier)
}

private val RefusedChange.text: Int
    get() =
        when (code) {
            null -> R.string.refused_storage
            "asset_trashed" -> R.string.refused_trashed
            "assets_not_found", "asset_not_found" -> R.string.refused_gone
            else -> R.string.refused_other
        }
