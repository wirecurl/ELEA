package elea.android.ui.hidden

import android.content.Context
import android.os.SystemClock
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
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
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import elea.android.R
import elea.android.hidden.FingerKeeper
import elea.android.hidden.HiddenGate
import elea.android.hidden.IdleWatch
import elea.android.hidden.doorOf
import elea.android.lock.LockedPages
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.Page
import elea.android.ui.components.PageScroll
import elea.android.ui.components.covered
import elea.android.ui.components.pageBarBottom
import elea.android.ui.photos.Absence
import elea.android.ui.photos.BarRoom
import elea.android.ui.photos.Empty
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Messages
import elea.android.ui.photos.PhotoGrid
import elea.android.ui.photos.PhotosState
import elea.android.ui.photos.Refreshing
import elea.android.ui.photos.Scrubber
import elea.android.ui.photos.StatusPill
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.rememberMonthsInView
import elea.android.ui.photos.rememberPhotosState
import elea.android.ui.photos.withRoomForBar
import elea.store.HiddenArea
import elea.store.HiddenPhoto
import elea.store.Library
import elea.store.Problem
import elea.store.SyncStatus
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.launch
import kotlin.time.Duration.Companion.milliseconds

private val NothingHidden = Absence(R.drawable.lucide_eye_off, R.string.hidden_empty_title, R.string.hidden_empty_text)

/**
 * What the user hides, once the password of their account or their [finger] has opened it, and only for as long as they
 * are here: it closes when they leave the page or the app or do nothing for a while. No picture of the screen shows it.
 */
@Composable
internal fun HiddenPage(
    library: Library,
    finger: FingerKeeper,
    pages: LockedPages,
    onBack: () -> Unit,
) {
    val area = library.hidden
    val gate = retain(library) { HiddenGate(doorOf(area), finger, library.userId) }
    val activity = LocalActivity.current
    val leave = { if (activity?.isChangingConfigurations != true) gate.leave() }
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { leave() }
    DisposableEffect(gate, pages) {
        pages.isSecret = true
        onDispose {
            pages.isSecret = false
            leave()
        }
    }
    val state by area.state.collectAsStateWithLifecycle()
    when (val shown = state) {
        HiddenArea.State.Closed -> ClosedArea(gate, onBack)
        is HiddenArea.State.Open -> OpenArea(library, gate, shown, onBack)
    }
}

@Composable
private fun OpenArea(
    library: Library,
    gate: HiddenGate,
    open: HiddenArea.State.Open,
    onBack: () -> Unit,
) {
    val area = library.hidden
    val context: Context = LocalContext.current.applicationContext
    val desk = retain(area) { HiddenDesk(context, area) }
    desk.show(open.photos)
    val state = rememberPhotosState()
    val status by library.status.collectAsStateWithLifecycle()
    val online = status.problem == null
    val labels = rememberLabels()
    val messages = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val watch =
        retain(desk, gate) {
            IdleWatch({ SystemClock.elapsedRealtime().milliseconds }, desk::keepOpen, gate::lock)
        }
    var question by remember { mutableStateOf<HiddenQuestion?>(null) }
    val act = { action: HiddenAction, photos: List<HiddenPhoto> ->
        val changed = changedBy(action, photos)
        when (action) {
            HiddenAction.UNHIDE, HiddenAction.RESTORE -> desk.act(action, changed)
            HiddenAction.TRASH, HiddenAction.DELETE -> question = HiddenQuestion(action, changed)
        }
    }

    desk.shelf?.let { if (state.grid.timeline == null) state.grid.place(it.timeline) }
    LaunchedEffect(desk, state) {
        snapshotFlow { desk.shelf }.filterNotNull().collectLatest { shelf ->
            state.show(shelf.timeline, stackOf = { null }, successor = { null })
            desk.images.retry()
        }
    }
    LaunchedEffect(area, online) { if (online) area.load() }
    LaunchedEffect(desk, online) { if (online) desk.images.retry() }
    LaunchedEffect(watch) { watch.run() }
    LaunchedEffect(watch, state) {
        // What a screen reader does never touches the page.
        snapshotFlow { Triple(state.viewer.key, state.grid.offset, state.selection.keys) }.drop(1).collect {
            watch.touched()
        }
    }

    Box(
        Modifier.fillMaxSize().pointerInput(watch) {
            awaitPointerEventScope {
                while (true) {
                    awaitPointerEvent(PointerEventPass.Initial)
                    watch.touched()
                }
            }
        },
    ) {
        Page(
            stringResource(R.string.hidden),
            remember(state) { PageScroll { if (state.isEmpty) state.empty.value else state.grid.offset } },
            Modifier.covered(state.views),
            onBack,
            actions = { AreaActions(gate, messages) },
            inView = rememberMonthsInView(state.grid, labels),
            header = { if (!state.isEmpty) AreaNote() },
        ) { covered ->
            Photos(state, desk, open, status, labels, covered.withRoomForBar()) { scope.launch { area.load() } }
        }
        Selected(state, desk, labels, act, Modifier.align(Alignment.BottomCenter))
        val shelf = desk.shelf
        if (shelf != null && state.views && state.grid.timeline === shelf.timeline) {
            HiddenViewer(
                state.viewer,
                state.grid,
                shelf,
                desk,
                labels,
                online,
                onActivity = watch::touched,
            ) { action, photo -> act(action, listOf(photo)) }
        }
        question?.let { asked ->
            HiddenDialog(
                asked,
                labels,
                onConfirm = {
                    question = null
                    desk.act(asked.action, asked.photos)
                },
                onDismiss = { question = null },
            )
        }
        val bars = with(LocalDensity.current) { if (state.views) state.viewer.barsHeight.toDp() else 0.dp }
        Messages(
            library,
            messages,
            Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(bottom = maxOf(BarRoom, bars + 12.dp)),
        )
    }
    Outcomes(desk, gate, messages, labels)
}

/** Says where else this is missing, and when the page closes. */
@Composable
private fun AreaNote() =
    Text(
        stringResource(R.string.hidden_note),
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
            .padding(start = 20.dp, end = 20.dp, bottom = 12.dp),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyMedium,
    )

@Composable
private fun RowScope.AreaActions(
    gate: HiddenGate,
    messages: SnackbarHostState,
) {
    IconAction(R.drawable.lucide_lock, stringResource(R.string.hidden_lock), onClick = gate::lock)
    if (!gate.hasFinger && !gate.canSetUpFinger) return
    var open by remember { mutableStateOf(false) }
    val scope = rememberCoroutineScope()
    val resources = LocalResources.current
    Box {
        IconAction(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.more_actions)) { open = true }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            val label = if (gate.hasFinger) R.string.hidden_finger_forget else R.string.hidden_finger_use
            DropdownMenuItem(
                text = { Text(stringResource(label)) },
                enabled = !gate.isBusy,
                leadingIcon = { EleaIcon(R.drawable.lucide_fingerprint_pattern, null, size = 20.dp) },
                onClick = {
                    open = false
                    if (gate.hasFinger) {
                        gate.forgetFinger()
                        scope.launch { messages.showSnackbar(resources.getString(R.string.hidden_finger_forgotten)) }
                    } else {
                        gate.setUpFinger()
                    }
                },
            )
        }
    }
}

@Composable
private fun Photos(
    state: PhotosState,
    desk: HiddenDesk,
    open: HiddenArea.State.Open,
    status: SyncStatus,
    labels: Labels,
    padding: PaddingValues,
    onRetry: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    Box(Modifier.fillMaxSize()) {
        Refreshing({ desk.area.load() }, padding) {
            when {
                desk.shelf == null && open.failure == null -> {
                    CircularProgressIndicator(Modifier.align(Alignment.Center))
                }

                desk.shelf == null || state.isEmpty -> {
                    val problem = status.problem ?: Problem.SERVER.takeIf { open.failure != null }
                    val told = status.copy(complete = desk.shelf != null, problem = problem)
                    Empty(NothingHidden, told, state.empty, padding, onRetry = onRetry)
                }

                else -> {
                    PhotoGrid(
                        state.grid,
                        desk.images,
                        state.selection,
                        labels,
                        absent = { state.viewer.entry },
                        marksShared = true,
                        onOpen = { key ->
                            val timeline = state.grid.timeline ?: return@PhotoGrid
                            val index = timeline.indexOf(key)
                            if (index >= 0) scope.launch { state.viewer.open(timeline, index) }
                        },
                        onMenu = null,
                        Modifier.fillMaxSize(),
                        padding,
                        pageBarBottom(),
                    )
                }
            }
        }
        if (desk.shelf != null && !state.isEmpty) {
            Scrubber(state.grid, labels, Modifier.align(Alignment.TopEnd).padding(padding))
            // The first sync says nothing about what is here.
            val told = status.copy(complete = true)
            StatusPill(told, size = null, labels, Modifier.align(Alignment.BottomCenter).padding(padding))
        }
    }
}

/** The bar for picked photos. */
@Composable
private fun Selected(
    state: PhotosState,
    desk: HiddenDesk,
    labels: Labels,
    onAction: (HiddenAction, List<HiddenPhoto>) -> Unit,
    modifier: Modifier,
) {
    val keys = state.selection.keys
    val shelf = desk.shelf
    val picked = remember(shelf, keys) { shelf?.photos.orEmpty().filter { it.key in keys } }
    BackHandler(picked.isNotEmpty() && !state.views) { state.selection.clear() }
    // Keeps its last text while it leaves.
    var last by remember { mutableStateOf(picked) }
    if (picked.isNotEmpty()) last = picked
    AnimatedVisibility(
        picked.isNotEmpty() && !state.views,
        modifier.safeDrawingPadding().padding(12.dp).widthIn(max = 480.dp),
        enter = fadeIn(),
        exit = fadeOut(),
    ) {
        HiddenSelectionBar(last, labels, enabled = !desk.isBusy, state.selection::clear) { onAction(it, last) }
    }
}

/** Tells what came of the last action, and why the finger could not be set up. */
@Composable
private fun Outcomes(
    desk: HiddenDesk,
    gate: HiddenGate,
    messages: SnackbarHostState,
    labels: Labels,
) {
    val resources = LocalResources.current
    val lifecycle = LocalLifecycleOwner.current
    LaunchedEffect(desk, messages, labels, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            desk.outcomes.collectLatest { messages.showSnackbar(it.text(resources, labels)) }
        }
    }
    gate.setUpProblem?.let { problem ->
        val text = problem.text()
        LaunchedEffect(problem) {
            messages.showSnackbar(text)
            gate.toldSetUpProblem()
        }
    }
}
