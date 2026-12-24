package elea.android.ui.guests

import android.graphics.Bitmap
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import elea.android.R
import elea.android.ui.components.IconAction
import elea.android.ui.components.Page
import elea.android.ui.components.PageScroll
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.Absence
import elea.android.ui.photos.BarRoom
import elea.android.ui.photos.Empty
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Messages
import elea.android.ui.photos.Placeholders
import elea.android.ui.photos.Refreshing
import elea.android.ui.photos.Selection
import elea.android.ui.photos.StatusPill
import elea.android.ui.photos.Wanted
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.viewer.ViewerState
import elea.android.ui.photos.withRoomForBar
import elea.store.GuestFile
import elea.store.GuestFileState
import elea.store.GuestFilter
import elea.store.Library
import elea.store.Problem
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.launch

private val GuestFilter.label: Int
    get() =
        when (this) {
            GuestFilter.WAITING -> R.string.guests_waiting
            GuestFilter.REFUSED -> R.string.guests_refused
        }

/** What to say when there are none; [enabled] tells whether guests can send anything. */
private fun GuestFilter.absence(enabled: Boolean): Absence =
    when (this) {
        GuestFilter.WAITING -> {
            val text = if (enabled) R.string.guests_empty_text else R.string.guests_disabled
            Absence(R.drawable.lucide_inbox, R.string.guests_empty_title, text)
        }

        GuestFilter.REFUSED -> {
            Absence(R.drawable.lucide_inbox, R.string.guests_refused_empty_title, R.string.guests_refused_empty_text)
        }
    }

/** What guests sent through links to the user's albums, for the user to decide about. */
@Composable
internal fun GuestsPage(
    desk: GuestDesk,
    library: Library,
    onBack: () -> Unit,
) {
    var filter by rememberSaveable { mutableStateOf(GuestFilter.WAITING) }
    val summary by desk.guests.summary.collectAsStateWithLifecycle()
    val list by desk.guests.list(filter).collectAsStateWithLifecycle()
    val status by library.status.collectAsStateWithLifecycle()
    val shelf = remember(list.files) { list.files?.let(::GuestShelf) }
    val online = status.problem == null
    // What the server has not confirmed may have been decided about long since.
    val canDecide = online && list.isCurrent && !desk.busy

    val selection = rememberSaveable(saver = Selection.Saver) { Selection() }
    val viewer = rememberSaveable(saver = ViewerState.Saver) { ViewerState() }
    val placeholders = remember { Placeholders() }
    val grid = rememberLazyGridState()
    val empty = rememberScrollState()
    val labels = rememberLabels()
    val messages = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val lifecycle = LocalLifecycleOwner.current
    // The files the user is asked about, to delete them for good.
    var asked by remember { mutableStateOf<List<GuestFile>?>(null) }

    LaunchedEffect(desk, filter, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { desk.guests.follow(filter) }
    }
    LaunchedEffect(shelf) { shelf?.let { selection.retain(it.timeline) } }
    LaunchedEffect(desk, shelf, online) { if (online) desk.images.retry() }
    BackHandler(enabled = !selection.isEmpty) { selection.clear() }

    val decide = { decision: GuestDecision, files: List<GuestFile> ->
        if (decision == GuestDecision.DELETE) asked = files else desk.decide(decision, files)
    }
    val files = shelf?.files.orEmpty()
    val views = viewer.key != null
    val direction = LocalLayoutDirection.current
    val density = LocalDensity.current
    var start by remember { mutableStateOf(0.dp) }
    var selectionBar by remember { mutableIntStateOf(0) }

    Box(Modifier.fillMaxSize()) {
        Page(
            stringResource(R.string.guests),
            remember(files.isEmpty()) { if (files.isEmpty()) PageScroll { empty.value } else grid.pageScroll() },
            // A screen reader must not wander through what the viewer covers.
            if (views) Modifier.clearAndSetSemantics {} else Modifier,
            onBack,
            header = {
                Header(
                    filter,
                    hasRefused = (summary?.refused ?: 0) > 0 || filter == GuestFilter.REFUSED,
                    isEmpty = files.isEmpty(),
                ) {
                    selection.clear()
                    grid.requestScrollToItem(0)
                    filter = it
                }
            },
        ) { covered ->
            val padding = covered.withRoomForBar()
            start = padding.calculateStartPadding(direction)
            val refresh =
                suspend {
                    library.refresh()
                    desk.guests.load(filter)
                }
            Box(Modifier.fillMaxSize()) {
                Refreshing(refresh, padding) {
                    if (shelf == null || files.isEmpty()) {
                        // Without the server nothing is known, which is something else than nothing being there.
                        val problem = status.problem ?: Problem.SERVER.takeIf { list.failure != null }
                        val told = status.copy(complete = shelf != null, problem = problem)
                        Empty(filter.absence(summary?.enabled != false), told, empty, padding) {
                            scope.launch { refresh() }
                        }
                    } else {
                        Shelf(
                            shelf,
                            desk.images,
                            placeholders,
                            selection,
                            grid,
                            labels,
                            padding,
                            absent = { viewer.key },
                        ) { scope.launch { viewer.open(shelf.timeline, it) } }
                    }
                }
                if (files.isNotEmpty() && selection.isEmpty) {
                    StatusPill(status, size = null, labels, Modifier.align(Alignment.BottomCenter).padding(padding))
                }
            }
        }
        val picked = remember(shelf, selection.keys) { shelf?.picked(selection).orEmpty() }
        AnimatedVisibility(
            picked.isNotEmpty() && !views,
            Modifier
                .align(Alignment.BottomCenter)
                .safeDrawingPadding()
                .padding(12.dp)
                .widthIn(max = 480.dp)
                .onSizeChanged { selectionBar = it.height },
            enter = fadeIn(),
            exit = fadeOut(),
        ) {
            GuestSelectionBar(picked, filter, online, canDecide, labels, selection::clear, { decide(it, picked) })
        }
        if (shelf != null && views) {
            GuestViewer(
                viewer,
                shelf,
                desk,
                filter,
                placeholders,
                labels,
                online,
                canDecide,
                tile = { index -> grid.tile(shelf, index, with(density) { start.toPx() }) },
                onTurn = { index ->
                    if (grid.itemAt(shelf, index) == null) scope.launch { grid.scrollToItem(shelf.itemOf(index)) }
                },
            ) { decision, file -> decide(decision, listOf(file)) }
        }
        asked?.let { about ->
            DeleteDialog(about.size, labels, onDismiss = { asked = null }) {
                asked = null
                desk.decide(GuestDecision.DELETE, about)
            }
        }
        val bars =
            with(density) {
                when {
                    views -> viewer.barsHeight.toDp() + 12.dp
                    picked.isEmpty() -> 0.dp
                    else -> selectionBar.toDp() + 12.dp
                }
            }
        Messages(
            library,
            messages,
            Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(bottom = maxOf(BarRoom, bars + 12.dp)),
        )
    }
    Outcomes(desk, messages, labels)
}

/** Tells what came of the last decision, and lets a refusal be taken back. */
@Composable
private fun Outcomes(
    desk: GuestDesk,
    messages: SnackbarHostState,
    labels: Labels,
) {
    val resources = LocalResources.current
    val lifecycle = LocalLifecycleOwner.current
    LaunchedEffect(desk, messages, labels, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            desk.outcomes.collectLatest {
                val refused = (it as? GuestOutcome.Done)?.takeIf { done -> done.decision == GuestDecision.REFUSE }
                val answer =
                    messages.showSnackbar(
                        it.text(resources, labels),
                        actionLabel = refused?.let { resources.getString(R.string.undo) },
                        duration = SnackbarDuration.Long,
                    )
                if (refused != null && answer == SnackbarResult.ActionPerformed) desk.undoRefusal(refused.ids)
            }
        }
    }
}

/** Which files are shown, once there are refused ones, and what becomes of them. */
@Composable
private fun Header(
    filter: GuestFilter,
    hasRefused: Boolean,
    isEmpty: Boolean,
    onFilter: (GuestFilter) -> Unit,
) {
    Column(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
            .padding(start = 20.dp, end = 20.dp, bottom = 8.dp),
        Arrangement.spacedBy(4.dp),
    ) {
        if (hasRefused) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                GuestFilter.entries.forEach {
                    FilterChip(it == filter, { onFilter(it) }, label = { Text(stringResource(it.label)) })
                }
            }
        }
        if (!isEmpty) {
            val note = if (filter == GuestFilter.WAITING) R.string.guests_note else R.string.guests_refused_note
            Text(
                stringResource(note),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}

private val Gap = 3.dp

@Composable
private fun Shelf(
    shelf: GuestShelf,
    images: ImageLoader<Bitmap>,
    placeholders: Placeholders,
    selection: Selection,
    state: LazyGridState,
    labels: Labels,
    contentPadding: PaddingValues,
    /** The key of the one that is out in the viewer. */
    absent: () -> Long?,
    onOpen: (Int) -> Unit,
) {
    val resources = LocalResources.current
    // The grid holds on to what is first: at the top, what comes before it would stay out of sight.
    DisposableEffect(state, shelf) {
        if (state.firstVisibleItemIndex == 0) state.requestScrollToItem(0, state.firstVisibleItemScrollOffset)
        onDispose {}
    }
    LaunchedEffect(images, shelf, state) {
        snapshotFlow { state.inView(shelf) }.distinctUntilChanged().collect { images.wantAround(shelf, it) }
    }
    // Large letters need fewer tiles in a line, or what stands on them has no room.
    val tile = 110.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.5f)
    val timeline = shelf.timeline
    LazyVerticalGrid(
        GridCells.Adaptive(tile),
        Modifier.fillMaxSize(),
        state,
        contentPadding,
        verticalArrangement = Arrangement.spacedBy(Gap),
        horizontalArrangement = Arrangement.spacedBy(Gap),
    ) {
        shelf.groups.forEach { group ->
            item(group.batch.id, { GridItemSpan(maxLineSpan) }, "batch") {
                BatchHeading(group, labels) {
                    selection.toggle(timeline, group.first until group.first + group.files.size)
                }
            }
            items(group.files, GuestFile::key, contentType = { "file" }) { file ->
                val index = shelf.indexOf(file.key) ?: return@items
                GuestTile(
                    file,
                    file.name(resources, labels),
                    file.note(resources, labels),
                    isPicked = if (selection.isEmpty) null else selection.contains(timeline, index),
                    image = {
                        images.arrivals
                        if (absent() == file.key) null else images[file.key] ?: placeholders[timeline, index]
                    },
                    onPick = { selection.toggle(file.key) },
                    onOpen = { onOpen(index) },
                )
            }
        }
    }
}

/** Who sent the files, where they go and until when they stay, which are lines of a stranger's text as they are. */
@Composable
private fun BatchHeading(
    group: GuestShelf.Group,
    labels: Labels,
    onPickAll: () -> Unit,
) {
    val batch = group.batch
    val name = stringResource(R.string.guests_named, batch.guest)
    Row(
        Modifier.padding(start = 20.dp, top = 16.dp, end = 8.dp, bottom = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f).semantics(mergeDescendants = true) { heading() }, Arrangement.spacedBy(2.dp)) {
            val quiet = MaterialTheme.colorScheme.onSurfaceVariant
            Text(name, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
            Text(
                batch.about(LocalResources.current),
                color = quiet,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.bodyMedium,
            )
            Text(labels.dayHere(batch.sentAt), color = quiet, style = MaterialTheme.typography.bodyMedium)
            group.files.filterNot(GuestFile::isRefused).minOfOrNull(GuestFile::deletedAt)?.let {
                val ends = stringResource(R.string.guests_deleted_on, labels.dayHere(it))
                Text(ends, color = quiet, style = MaterialTheme.typography.bodyMedium)
            }
        }
        IconAction(R.drawable.lucide_list_checks, stringResource(R.string.guests_pick_all, name), onClick = onPickAll)
    }
}

@Composable
private fun DeleteDialog(
    count: Int,
    labels: Labels,
    onDismiss: () -> Unit,
    onConfirm: () -> Unit,
) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text(labels.count(R.plurals.guests_delete_title, count)) },
    text = { Text(stringResource(R.string.guests_delete_text)) },
    confirmButton = { TextButton(onConfirm) { Text(stringResource(R.string.guests_delete)) } },
    dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
)

/** The indices of the files on the screen; null for none. */
private fun LazyGridState.inView(shelf: GuestShelf): IntRange? {
    val shown = layoutInfo.visibleItemsInfo.mapNotNull { shelf.indexOf(it.key) }
    return if (shown.isEmpty()) null else shown.min()..shown.max()
}

private fun LazyGridState.itemAt(
    shelf: GuestShelf,
    index: Int,
) = shelf.timeline.key(index).let { key -> layoutInfo.visibleItemsInfo.firstOrNull { it.key == key } }

/** Where the tile of the file at [index] is on the screen, the grid beginning at [start]. */
private fun LazyGridState.tile(
    shelf: GuestShelf,
    index: Int,
    start: Float,
): Rect? {
    val item = itemAt(shelf, index) ?: return null
    val top = item.offset.y - layoutInfo.viewportStartOffset
    return Rect(
        Offset(item.offset.x + start, top.toFloat()),
        Size(item.size.width.toFloat(), item.size.height.toFloat()),
    )
}

/** As many pixels as a tile has on most phones. */
private const val PIXELS = 256

/** Loads the pictures of the files in view, then of as many after and before them; only those looked into have one. */
private fun ImageLoader<Bitmap>.wantAround(
    shelf: GuestShelf,
    view: IntRange?,
) {
    if (view == null) return
    val screen = view.count()
    val order = view + (view.last + 1..view.last + screen) + (view.first - 1 downTo view.first - screen)
    val wanted = order.filter { shelf.files.getOrNull(it)?.state == GuestFileState.READY }
    want(
        Wanted(
            LongArray(wanted.size) { shelf.timeline.key(wanted[it]) },
            IntArray(wanted.size) { shelf.timeline.version(wanted[it]) },
            PIXELS,
        ),
        fetch = true,
    )
}
