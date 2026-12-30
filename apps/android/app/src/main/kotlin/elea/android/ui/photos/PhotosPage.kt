package elea.android.ui.photos

import android.content.Context
import android.graphics.Bitmap
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.pulltorefresh.PullToRefreshDefaults
import androidx.compose.material3.pulltorefresh.rememberPullToRefreshState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import elea.android.R
import elea.android.ui.MemoryRoute
import elea.android.ui.Nav
import elea.android.ui.PhotosRoute
import elea.android.ui.SharedLibraryRoute
import elea.android.ui.albums.AddToAlbum
import elea.android.ui.components.IconAction
import elea.android.ui.components.Page
import elea.android.ui.components.PageScroll
import elea.android.ui.components.covered
import elea.android.ui.components.pageBarBottom
import elea.android.ui.corrections.CorrectionOutcomes
import elea.android.ui.corrections.CorrectionQuestion
import elea.android.ui.corrections.CorrectionQuestions
import elea.android.ui.corrections.rememberCorrectionEdits
import elea.android.ui.household.InvitationRow
import elea.android.ui.household.rememberReceived
import elea.android.ui.memories.ReminderOffer
import elea.android.ui.people.PeopleEdits
import elea.android.ui.people.PeopleOutcomes
import elea.android.ui.people.PersonQuestions
import elea.android.ui.people.correct
import elea.android.ui.people.rememberPeopleEdits
import elea.android.ui.photos.comparison.ComparisonBarRoom
import elea.android.ui.photos.comparison.ComparisonPage
import elea.android.ui.photos.comparison.ComparisonSaver
import elea.android.ui.photos.comparison.Comparisons
import elea.android.ui.photos.copies.CopiesDialogs
import elea.android.ui.photos.copies.copySubject
import elea.android.ui.photos.copies.makesCopies
import elea.android.ui.photos.copies.rememberCopying
import elea.android.ui.photos.edit.EditOutcomes
import elea.android.ui.photos.edit.LookPage
import elea.android.ui.photos.edit.rememberLookRun
import elea.android.ui.photos.edit.rememberPhotoEdits
import elea.android.ui.photos.slideshow.Slideshow
import elea.android.ui.photos.slideshow.SlideshowPage
import elea.android.ui.photos.trim.trimsVideos
import elea.android.ui.photos.viewer.Viewer
import elea.android.ui.photos.viewer.ViewerState
import elea.android.ui.theme.Motion
import elea.core.Comparison
import elea.store.AlbumChange
import elea.store.Change
import elea.store.FoundRow
import elea.store.Library
import elea.store.PhotoContent
import elea.store.Scope
import elea.store.Stack
import elea.store.Subject
import elea.store.SyncStatus
import elea.store.Timeline
import elea.store.TimelineView
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.time.LocalDate

/** What a [PhotosPage] shows and what the user does with it; outlasts the end of the process. */
@Stable
internal class PhotosState(
    val grid: GridState,
    val selection: Selection,
    val viewer: ViewerState,
    /** Of what stands in place of photos where there are none. */
    val empty: ScrollState,
    running: MutableState<Slideshow<Bitmap>?> = mutableStateOf(null),
    compared: MutableState<Comparison?> = mutableStateOf(null),
) {
    /** The one that runs above everything else; lost when the process ends. */
    var slideshow: Slideshow<Bitmap>? by running
        private set

    /** The one that is open above everything else. */
    var comparison: Comparison? by compared

    /** Something runs or is open above an open photo. */
    val coversPhoto: Boolean get() = slideshow != null || comparison != null

    /** A photo is open and covers everything. */
    val views: Boolean get() = viewer.key != null

    /** Something of the page takes the place of the tab bar: an open photo or the bar for picked ones. */
    val coversTabBar: Boolean get() = (views && !viewer.closing) || !selection.isEmpty || coversPhoto

    val isEmpty: Boolean get() = grid.timeline?.size == 0

    /** The index of the last photo in view, in the grid or alone; less than none before there are any. */
    val lastInView: Int
        get() {
            val open = grid.timeline?.let(viewer::indexIn) ?: -1
            return maxOf(open, slideshow?.index ?: -1, grid.stage()?.tiles()?.last ?: -1)
        }

    /** Shows the [picked] ones if there are several, or else all from that one, the open one or the first in view on. */
    fun startSlideshow(picked: Set<Long>? = null) {
        val timeline = grid.timeline ?: return
        val index =
            if (picked == null) {
                viewer.indexIn(timeline) ?: grid.firstInView
            } else {
                (0 until timeline.size).firstOrNull { timeline.key(it) in picked }
            }
        if (index != null) slideshow = Slideshow(timeline, index, picked?.takeIf { it.size > 1 })
    }

    /** Ends it at the photo it is at: in the viewer or, with some picked, among those. */
    fun endSlideshow() {
        val slide = slideshow?.shown
        slideshow = null
        val timeline = grid.timeline ?: return
        val index = slide?.let { timeline.indexOf(it.key) }?.takeIf { it >= 0 } ?: return
        grid.reveal(index)
        if (selection.isEmpty) viewer.show(timeline, index)
    }

    /**
     * Shows [timeline], in which what is open or picked may stand under another key: one that [successor] knows, or that
     * of another photo of its stack, which [stackOf] knows.
     */
    suspend fun show(
        timeline: Timeline,
        stackOf: suspend (Long) -> Stack?,
        successor: suspend (Long) -> Long?,
    ) {
        val open = viewer.key
        val held = selection.keys + setOfNotNull(open)
        val names = HashMap<Long, Long>()
        val entries = HashMap<Long, Long>()
        val stacks = HashMap<Long, Stack>()
        if (held.isNotEmpty()) {
            val missing = missingFrom(timeline, held)
            missing.forEach { key -> successor(key)?.let { names[key] = it } }
            (missing + setOfNotNull(open)).forEach { key -> stackOf(names[key] ?: key)?.let { stacks[key] = it } }
            val absent = missingFrom(timeline, stacks.values.flatMap { keysOf(it.photos) }.toSet())
            for ((key, stack) in stacks) {
                if (stack.current != (names[key] ?: key)) {
                    // Only the viewer goes on to the next one of a stack that a photo left.
                    if (key != open) continue
                    names[key] = stack.current
                }
                keysOf(stack.photos).firstOrNull { it !in absent }?.let { entries[key] = it }
            }
        }
        grid.show(timeline) {
            // Meanwhile it may have been turned to another one of the stack, which the same photo stands for.
            val now = viewer.key
            val key = if (now == open) names[open] ?: open else now?.takeIf { it in stacks[open] }
            if (key != null) viewer.follow(timeline, key, entries[open] ?: key)
            selection.retain(timeline, names + entries)
        }
    }

    private operator fun Stack?.contains(key: Long) = this != null && photos.indexOf(key) >= 0

    private fun keysOf(timeline: Timeline) = (0 until timeline.size).map(timeline::key)

    private suspend fun missingFrom(
        timeline: Timeline,
        keys: Set<Long>,
    ): Set<Long> =
        withContext(Dispatchers.Default) {
            val missing = keys.toHashSet()
            for (index in 0 until timeline.size) missing -= timeline.key(index)
            missing
        }
}

@Composable
internal fun rememberPhotosState(): PhotosState {
    val grid = rememberSaveable(saver = GridState.Saver) { GridState() }
    val selection = rememberSaveable(saver = Selection.Saver) { Selection() }
    val viewer = rememberSaveable(saver = ViewerState.Saver) { ViewerState() }
    val empty = rememberScrollState()
    val slideshow = retain { mutableStateOf<Slideshow<Bitmap>?>(null) }
    val comparison = rememberSaveable(stateSaver = ComparisonSaver) { mutableStateOf(null) }
    return remember(grid, selection, viewer, empty, slideshow, comparison) {
        PhotosState(grid, selection, viewer, empty, slideshow, comparison)
    }
}

/** Photos and videos of the [library] for a [PhotosPage] to show, which do with them what they can in [view]. */
@Stable
internal interface PhotoSource {
    val library: Library
    val view: TimelineView
    val images: ImageLoader<Bitmap>

    /** The libraries they are from. */
    val scope: Scope

    /** What they have in common. */
    val subject: Subject

    /** The id of the person they are here for showing, on whose page they can be said not to; null elsewhere. */
    val person: String? get() = null

    /** What they are here for showing, of which can be said that they do not; null elsewhere. */
    val content: PhotoContent? get() = subject.collection?.content

    /** Null until it is known. */
    val timeline: Timeline?

    /** Whether to mark those in the shared library, which says nothing where all are. */
    val marksShared: Boolean get() = true

    /** The words that were searched for, to mark in the text of the photos. */
    val find: String? get() = null

    /** The rows of text by which some of them were found, by their keys. */
    val rows: Map<Long, List<FoundRow>> get() = emptyMap()

    /** Whether they can be taken out of what they are shown in, which is an album somebody fills by hand. */
    val takesOut: Boolean get() = view is TimelineView.Album

    /** What the user can do about the photo with this [key] being the cover of what they are shown in; null for nothing. */
    fun ofCover(key: Long): Action? = null

    /** What to say when there are none. */
    val absence: Absence get() = view.absence

    /** The stack of the photo with this [key] as far as it is shown here, and again whenever it changed. */
    fun stack(key: Long): Flow<Stack?> = library.stack(key, view, scope, subject)

    /** The photos with these [keys], each with all of its stack that is shown here. */
    suspend fun withStacks(keys: LongArray): Timeline = library.withStacks(keys, view, scope, subject)
}

/** The photos and videos of a [view] of [library]: what outlasts a rotation, which is the timeline and the images. */
@Stable
internal class Photos(
    context: Context,
    override val library: Library,
    override val view: TimelineView,
    scope: Scope,
    override val subject: Subject,
    /** The id of the notice that tells of them, of what is in the trash; null for all. */
    private val notice: String?,
    /** The memory they belong to; null for all. */
    private val memory: MemoryOf?,
    /** Whether [memories] are wanted. */
    private val remembers: Boolean,
) : PhotoSource,
    RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    override val images = thumbnails(context, library, work)
    override var timeline: Timeline? by mutableStateOf(null)
        private set

    override var scope: Scope by mutableStateOf(scope)

    /** The day it is, whose [memories] are shown. */
    var today: LocalDate by mutableStateOf(LocalDate.now())

    /** The key of a photo to open that was asked for outside the app. */
    var asked: Long? by mutableStateOf(null)

    /** The first ones come together with the [timeline], so that nothing moves down for them. */
    var memories: Memories? by mutableStateOf(null)
        private set

    override val person: String? = subject.people.singleOrNull()

    override val marksShared: Boolean get() = scope != Scope.SHARED

    override val absence: Absence
        get() = if (view == TimelineView.LIBRARY && scope == Scope.SHARED) NothingShared else view.absence

    override fun onRetained() {
        work.launch {
            snapshotFlow { scope }.collectLatest { scope ->
                combine(timelines(scope), if (remembers) memories(scope) else flowOf(null), ::Pair)
                    .collect { (newTimeline, newMemories) ->
                        timeline = newTimeline
                        memories = newMemories
                    }
            }
        }
    }

    private fun timelines(scope: Scope): Flow<Timeline> =
        when {
            notice != null -> library.household.trashOf(notice)
            memory != null -> library.memory(memory.day, memory.year, scope)
            else -> library.timeline(view, scope, subject)
        }

    @OptIn(ExperimentalCoroutinesApi::class)
    private fun memories(scope: Scope): Flow<Memories> =
        snapshotFlow { today }.flatMapLatest { day -> library.memories(day, scope).map { Memories(day, scope, it) } }

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

@Composable
internal fun rememberPhotos(
    library: Library,
    view: TimelineView,
    scope: Scope = Scope.ALL,
    subject: Subject = Subject.ANY,
    notice: String? = null,
    memory: MemoryOf? = null,
    remembers: Boolean = false,
): Photos {
    val context = LocalContext.current.applicationContext
    return retain(library, view, scope, subject, notice, memory, remembers) {
        Photos(context, library, view, scope, subject, notice, memory, remembers)
    }
}

private val NothingShared =
    Absence(R.drawable.lucide_users, R.string.photos_empty_shared_title, R.string.photos_empty_shared_text)

/** The tab with all photos. [onCover] tells whether something of it takes the place of the tab bar. */
@Composable
internal fun PhotosTab(
    photos: Photos,
    shown: ShownLibraries,
    nav: Nav,
    onCover: (Boolean) -> Unit,
) {
    val state = rememberPhotosState()
    val cover by rememberUpdatedState(onCover)
    LaunchedEffect(nav, state) {
        nav.reselected.filter { it == PhotosRoute }.collect { state.grid.scrollToTop() }
    }
    LaunchedEffect(state) { snapshotFlow { state.coversTabBar }.collect { cover(it) } }
    DisposableEffect(state) { onDispose { cover(false) } }
    val invitations by rememberReceived(photos.library)
    val context = LocalContext.current.applicationContext
    val lifecycle = LocalLifecycleOwner.current
    LaunchedEffect(photos, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            days(clockChanges(context)).collect { photos.today = it }
        }
    }
    LaunchedEffect(photos, shown, state) {
        snapshotFlow { photos.asked.takeIf { state.grid.timeline != null } }.filterNotNull().collect { key ->
            photos.asked = null
            if (shown.leavesOut) {
                val filtered = state.grid.timeline
                shown.scope = Scope.ALL
                snapshotFlow { state.grid.timeline }.first { it !== filtered }
            }
            val timeline = state.grid.timeline ?: return@collect
            val index = timeline.indexOf(key)
            if (index < 0) return@collect
            state.grid.reveal(index)
            state.viewer.open(timeline, index)
        }
    }
    val covers = rememberCovers(photos.library)
    val status by photos.library.status.collectAsStateWithLifecycle()
    LaunchedEffect(covers, photos.memories, status.problem) { if (status.problem == null) covers.retry() }
    val labels = rememberLabels()
    val sides = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)
    PhotosPage(
        photos,
        stringResource(R.string.photos),
        state,
        actions = { if (shown.hasChoice) LibraryFilter(shown.scope) { shown.scope = it } },
        header = {
            PhoneOffer()
            InvitationRow(invitations, Modifier.windowInsetsPadding(sides).padding(bottom = 16.dp)) {
                nav.open(SharedLibraryRoute)
            }
        },
        lead = {
            Column {
                MemoriesRow(photos.memories, covers, labels) { memories, memory, picks ->
                    nav.open(MemoryRoute(memories.day.toString(), memory.year, memories.scope.key, picks))
                }
                if (photos.memories?.all?.isNotEmpty() == true) ReminderOffer(Modifier.padding(bottom = 16.dp))
            }
        },
    )
}

/** The favourites, the archive, the trash or an album. */
@Composable
fun CollectionPage(
    library: Library,
    view: TimelineView,
    title: String,
    onBack: () -> Unit,
    actions: @Composable RowScope.() -> Unit = {},
) {
    val photos = rememberPhotos(library, view)
    PhotosPage(photos, title, rememberPhotosState(), onBack, actions, header = {
        if (view == TimelineView.TRASH && photos.timeline.let { it != null && it.size > 0 }) {
            Text(
                stringResource(R.string.trash_note),
                Modifier
                    .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
                    .padding(start = 20.dp, end = 20.dp, bottom = 12.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    })
}

/**
 * Photos and videos from edge to edge, and the one that is open above everything. The page's [header] scrolls away with
 * its title, and the [lead] with the photos it stands above. What stands [instead] of the photos scrolls with
 * [PhotosState.empty], and the [notice] floats over them. What is said about the people in them goes to [edits], and what
 * the page tells of to [messages].
 */
@Composable
internal fun PhotosPage(
    photos: PhotoSource,
    title: String,
    state: PhotosState,
    onBack: (() -> Unit)? = null,
    actions: @Composable RowScope.() -> Unit = {},
    header: @Composable () -> Unit = {},
    lead: @Composable () -> Unit = {},
    instead: (@Composable (PaddingValues) -> Unit)? = null,
    notice: Notice? = null,
    onRefresh: suspend () -> Unit = photos.library::refresh,
    edits: PeopleEdits = rememberPeopleEdits(photos.library),
    messages: SnackbarHostState = remember { SnackbarHostState() },
) {
    val (library, view) = photos.library to photos.view
    val grid = state.grid
    val status by library.status.collectAsStateWithLifecycle()
    val labels = rememberLabels()
    val scope = rememberCoroutineScope()
    val resources = LocalResources.current
    val isMember by library.hasSharedLibrary.collectAsStateWithLifecycle(false)
    var adds by rememberSaveable { mutableStateOf(false) }
    val sharing = rememberSharing(library)
    val copying = rememberCopying(library)
    val deletion = rememberPhoneDeletion(library)
    val corrections = rememberCorrectionEdits(library)
    val photoEdits = rememberPhotoEdits(library)
    val lookRun = rememberLookRun(library, photoEdits)
    val hidings = rememberHidings(library)
    val labellings = rememberLabellings(library)
    val comparisons =
        remember(state, photos, messages, labels, resources, scope) {
            Comparisons(state, photos, messages, labels, resources, scope)
        }

    // The timeline that outlasted a rotation is there in the first frame.
    if (grid.timeline == null) photos.timeline?.let { grid.place(it) }
    LaunchedEffect(grid, photos) {
        snapshotFlow { photos.timeline }.filterNotNull().collectLatest {
            state.show(it, stackOf = { key -> photos.stack(key).first() }, library.phone::successor)
            photos.images.retry()
        }
    }
    LaunchedEffect(photos, status.problem) { if (status.problem == null) photos.images.retry() }

    var menu by remember { mutableStateOf<MenuAt?>(null) }
    val open = { key: Long, edits: Boolean ->
        val timeline = grid.timeline
        val index = timeline?.indexOf(key) ?: -1
        if (timeline != null && index >= 0) {
            scope.launch {
                state.viewer.open(timeline, index)
                if (edits) state.viewer.edit()
            }
        }
    }

    val isCovered = state.coversPhoto || lookRun.question != null
    Box(Modifier.fillMaxSize()) {
        Page(
            title,
            remember(state, instead != null) {
                PageScroll { if (instead != null || state.isEmpty) state.empty.value else grid.offset }
            },
            Modifier.covered(state.views || isCovered),
            onBack,
            actions = {
                if (instead == null && !state.isEmpty && view != TimelineView.TRASH) {
                    IconAction(R.drawable.lucide_monitor_play, stringResource(R.string.slideshow)) {
                        state.startSlideshow()
                    }
                }
                actions()
            },
            inView = rememberMonthsInView(grid, labels),
            header = header,
        ) { covered ->
            Timeline(
                photos,
                state,
                status,
                labels,
                covered.withRoomForBar(),
                lead,
                instead,
                notice,
                onRefresh,
                onOpen = { open(it, false) },
                onMenu = { menu = it },
            )
        }
        // All of them are in [shown].
        val act = { action: Action, keys: LongArray, shown: Timeline ->
            val change = action.change
            when {
                change == Change.SHARE || change == Change.UNSHARE -> {
                    scope.launch {
                        library.move(moveOf(shown, keys.toSet(), change), change, messages, resources, labels)
                    }
                }

                change != null -> {
                    scope.launch { library.change(change, keys) }
                }

                action == Action.ADD_TO_ALBUM -> {
                    adds = true
                }

                action == Action.SEND -> {
                    sharing.start(inOrder(shown, keys))
                }

                action == Action.COPIES -> {
                    copying.ask(copySubject(shown, keys))
                }

                action == Action.NOT_THIS_PERSON || action == Action.SOMEBODY_ELSE -> {
                    scope.launch { edits.correct(photos, action, keys, alone = state.views, labels) }
                }

                action == Action.SLIDESHOW -> {
                    state.startSlideshow(picked = keys.toSet().takeUnless { state.views })
                }

                action == Action.COMPARE -> {
                    comparisons.start(shown, keys.toSet())
                }

                action == Action.COMPARE_NEARBY -> {
                    comparisons.startNearby(keys.single())
                }

                action == Action.CORRECT_TIME -> {
                    corrections.ask(CorrectionQuestion.Time(keys))
                }

                action == Action.CORRECT_LOCATION -> {
                    corrections.ask(CorrectionQuestion.Location(keys))
                }

                action == Action.CORRECT_CONTENT -> {
                    corrections.ask(CorrectionQuestion.Contents(keys.single()))
                }

                action.denies != null -> {
                    corrections.deny(action.denies, keys)
                }

                action == Action.EDIT || action == Action.TRIM -> {
                    state.viewer.edit()
                }

                action == Action.TURN_LEFT -> {
                    photoEdits.turn(-1, keys)
                }

                action == Action.TURN_RIGHT -> {
                    photoEdits.turn(1, keys)
                }

                action == Action.LOOK -> {
                    lookRun.ask(keys)
                }

                action == Action.COPY_COLOUR -> {
                    photoEdits.copyColour(keys)
                }

                action == Action.PASTE_COLOUR -> {
                    photoEdits.pasteColour(keys)
                }

                action == Action.VERSIONS -> {
                    state.viewer.lookThroughVersions()
                }

                action == Action.RESET_EDIT -> {
                    val (videos, photos) = keys.partition { shown.isVideo(shown.indexOf(it)) }
                    if (photos.isNotEmpty()) photoEdits.reset(photos.toLongArray())
                    videos.forEach { photoEdits.trim(it, part = null) }
                }

                action == Action.DELETE_FROM_PHONE -> {
                    deletion.asked = keys
                }

                action == Action.HIDE -> {
                    hidings.ask(keys)
                }

                action == Action.LABELS -> {
                    labellings.ask(keys)
                }

                view is TimelineView.Album && (action == Action.USE_AS_COVER || action == Action.RESET_COVER) -> {
                    val chooses = action == Action.USE_AS_COVER
                    val done = if (chooses) R.string.album_cover_chosen else R.string.album_cover_reset
                    scope.launch {
                        val change = AlbumChange.Cover(view.id, if (chooses) keys.single() else null)
                        if (library.change(listOf(change))) messages.showSnackbar(resources.getString(done))
                    }
                }

                view is TimelineView.Album -> {
                    scope.launch { library.change(listOf(AlbumChange.Remove(view.id, keys))) }
                }
            }
        }
        Selected(
            state,
            photos,
            isMember,
            labels,
            isCovered,
            menu,
            onCloseMenu = { menu = null },
            onOpen = open,
        ) { action, keys, shown ->
            if (action.takesStacks) {
                scope.launch { photos.withStacks(keys).let { all -> act(action, LongArray(all.size, all::key), all) } }
            } else {
                act(action, keys, shown)
            }
        }
        val timeline = grid.timeline
        // Its bars and videos would get in the way of what is above it.
        if (timeline != null && state.views && !state.coversPhoto) {
            Viewer(
                state.viewer,
                grid,
                timeline,
                photos,
                labels,
                messages,
                edits,
                corrections,
                photoEdits,
                online = status.problem == null,
                onAction = { action, key, shown -> act(action, longArrayOf(key), shown) },
                onChange = { change, key, done ->
                    scope.launch {
                        if (library.change(change, longArrayOf(key))) messages.showSnackbar(resources.getString(done))
                    }
                },
            )
        }
        LookPage(lookRun, library, labels)
        ShareDialog(sharing, labels, onShared = state.selection::clear)
        CopiesDialogs(copying, library, labels, onShared = state.selection::clear)
        PhoneDeletionDialog(deletion, labels)
        HideDialogs(hidings, labels)
        LabelsDialog(labellings, library, labels)
        if (adds) {
            AddToAlbum(
                library,
                keys = state.viewer.key?.let(::longArrayOf) ?: state.selection.keys.toLongArray(),
                onAdd = { changes, message ->
                    adds = false
                    scope.launch {
                        if (!library.change(changes)) return@launch
                        state.selection.clear()
                        messages.showSnackbar(message)
                    }
                },
                onDismiss = { adds = false },
            )
        }
        PersonQuestions(library, edits, onInstead = state.selection::clear, onFramed = state.viewer::endFraming)
        PeopleOutcomes(edits, messages)
        CorrectionQuestions(library, corrections, labels)
        EditOutcomes(photoEdits, messages, labels, onStyled = state.selection::clear)
        HideOutcomes(hidings, messages, labels)
        LabelOutcomes(labellings, messages, labels, onDone = state.selection::clear)
        CorrectionOutcomes(corrections, messages, labels, onDone = state.selection::clear)
        state.comparison?.let {
            ComparisonPage(it, library, labels, online = status.problem == null, comparisons)
        }
        val bars =
            when {
                state.comparison != null -> ComparisonBarRoom
                state.views -> with(LocalDensity.current) { state.viewer.barsHeight.toDp() }
                else -> 0.dp
            }
        Messages(
            library,
            messages,
            Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(bottom = maxOf(BarRoom, bars + 12.dp)),
        )
        state.slideshow?.let { show ->
            LaunchedEffect(show) { snapshotFlow { grid.timeline }.filterNotNull().collect(show::follow) }
            SlideshowPage(show, library, labels, state::endSlideshow)
        }
    }
}

private fun inOrder(
    timeline: Timeline,
    keys: LongArray,
): List<Long> {
    val wanted = keys.toHashSet()
    return (0 until timeline.size).map(timeline::key).filter { it in wanted }
}

/** Names the months in view; only another month, not every pixel, makes it work. */
@Composable
internal fun rememberMonthsInView(
    grid: GridState,
    labels: Labels,
): () -> String? =
    remember(grid, labels) {
        val shown = derivedStateOf { grid.monthsInView }
        return@remember {
            shown.value?.let { range ->
                grid.timeline?.let { timeline ->
                    val months = timeline.months
                    labels.months(months[range.first].month, months[range.last].month, timeline.placedBy)
                }
            }
        }
    }

/** What a bar that floats at the bottom takes, with some air above it. */
internal val BarRoom = 84.dp

/** Pages without the tab bar need the room for the bar for picked photos, or the last ones could not be picked. */
@Composable
internal fun PaddingValues.withRoomForBar(): PaddingValues {
    val direction = LocalLayoutDirection.current
    val window = WindowInsets.safeDrawing.asPaddingValues()
    return PaddingValues(
        start = calculateStartPadding(direction),
        top = calculateTopPadding(),
        end = calculateEndPadding(direction),
        bottom = calculateBottomPadding().coerceAtLeast(window.calculateBottomPadding() + BarRoom),
    )
}

/** The grid with what floats over it. */
@Composable
private fun Timeline(
    photos: PhotoSource,
    state: PhotosState,
    status: SyncStatus,
    labels: Labels,
    contentPadding: PaddingValues,
    lead: @Composable () -> Unit,
    instead: (@Composable (PaddingValues) -> Unit)?,
    notice: Notice?,
    onRefresh: suspend () -> Unit,
    onOpen: (Long) -> Unit,
    onMenu: (MenuAt) -> Unit,
) {
    val grid = state.grid
    val library = photos.library
    val scope = rememberCoroutineScope()
    Box(Modifier.fillMaxSize()) {
        Refreshing(onRefresh, contentPadding) {
            if (instead != null) {
                instead(contentPadding)
            } else if (state.isEmpty) {
                Empty(photos.absence, status, state.empty, contentPadding) { scope.launch { library.refresh() } }
            } else {
                PhotoGrid(
                    grid,
                    photos.images,
                    state.selection,
                    labels,
                    absent = { state.viewer.entry },
                    photos.marksShared,
                    onOpen,
                    onMenu,
                    Modifier.fillMaxSize(),
                    contentPadding,
                    pageBarBottom(),
                    remember(photos.rows, labels) { photos.rows.mapValues { (_, rows) -> labels.found(rows) } },
                    lead,
                )
            }
        }
        val timeline = grid.timeline
        if (timeline != null && !state.isEmpty && instead == null) {
            // It goes by month.
            if (!timeline.isRanked) Scrubber(grid, labels, Modifier.align(Alignment.TopEnd).padding(contentPadding))
            val bottom = Modifier.align(Alignment.BottomCenter).padding(contentPadding)
            StatusPill(status, timeline.size, labels, bottom, notice)
        }
    }
}

@Composable
internal fun Refreshing(
    onRefresh: suspend () -> Unit,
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
                    onRefresh()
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

/** The [menu] of the one photo that is [picked]. */
@Composable
private fun MenuOfPicked(
    menu: MenuAt?,
    picked: Picked?,
    library: Library,
    offers: List<Offer>,
    onOpen: (Long, Boolean) -> Unit,
    onAction: (Action) -> Unit,
    onDismiss: () -> Unit,
) {
    // The timeline does not say whether a photo is edited.
    val asset by remember(library, menu) { menu?.let { library.asset(it.key) } ?: flowOf(null) }.collectAsState(null)
    PhotoMenu(
        menu,
        menuOf(
            offers,
            isVideo = picked != null && picked.videos > 0,
            isEdited = asset?.takeIf { it.key == menu?.key }?.let { it.edit != null || it.trim != null } == true,
            trim = picked?.let { trimOf(it, trims = trimsVideos(library)) },
        ),
        onOpen = { menu?.let { onOpen(it.key, false) } },
        onAction = {
            if (it == Action.EDIT || it == Action.TRIM) menu?.let { photo -> onOpen(photo.key, true) } else onAction(it)
        },
        onDismiss,
    )
}

/** After which the photos stay picked: what may not come to pass, and turning, which is done until it is right. */
private val KeepsPicked =
    setOf(
        Action.ADD_TO_ALBUM,
        Action.SEND,
        Action.COPIES,
        Action.SLIDESHOW,
        Action.COMPARE,
        Action.COMPARE_NEARBY,
        Action.DELETE_FROM_PHONE,
        Action.HIDE,
        Action.LABELS,
        Action.SOMEBODY_ELSE,
        Action.CORRECT_TIME,
        Action.CORRECT_LOCATION,
        Action.CORRECT_CONTENT,
        Action.TURN_LEFT,
        Action.TURN_RIGHT,
        Action.LOOK,
    )

/** The bar for picked photos, the [menu] of the first one, and the question before they go to the trash. */
@Composable
private fun BoxScope.Selected(
    state: PhotosState,
    photos: PhotoSource,
    isMember: Boolean,
    labels: Labels,
    isCovered: Boolean,
    menu: MenuAt?,
    onCloseMenu: () -> Unit,
    /** Opens the photo with a key, to edit it if so. */
    onOpen: (Long, Boolean) -> Unit,
    onAction: (Action, LongArray, Timeline) -> Unit,
) {
    val selection = state.selection
    val timeline = state.grid.timeline
    val keys = selection.keys
    val picked = remember(timeline, keys) { timeline?.let { all -> pickedOf(all) { all.key(it) in keys } } }
    val colour by photos.library.copiedColour.collectAsStateWithLifecycle()
    val recognises by photos.library.recognises.collectAsStateWithLifecycle(false)
    val hasLabels by photos.library.tellsLabels.collectAsStateWithLifecycle(false)
    val copies = makesCopies(photos.library)
    var trashing by remember { mutableStateOf(false) }
    val act = { action: Action ->
        timeline?.let { onAction(action, keys.toLongArray(), it) }
        if (action !in KeepsPicked) selection.clear()
    }

    val offersOf = { shown: Picked ->
        actionsFor(
            photos.view,
            shown,
            isMember,
            ofPerson = photos.person != null,
            ofContent = photos.content,
            takenOut = photos.takesOut,
            cover = keys.singleOrNull()?.let(photos::ofCover),
            hasColour = colour != null,
            recognises = recognises,
            hasLabels = hasLabels,
            copies = copies,
        )
    }
    val ask = { action: Action -> if (action == Action.TRASH) trashing = true else act(action) }

    BackHandler(enabled = picked != null) { selection.clear() }
    // Keeps its last text while it leaves.
    var last by remember { mutableStateOf(picked) }
    if (picked != null) last = picked
    val asked = menu?.takeIf { it.key == keys.singleOrNull() }
    LaunchedEffect(menu, asked) { if (asked == null) onCloseMenu() }
    MenuOfPicked(
        asked,
        picked,
        photos.library,
        picked?.let(offersOf).orEmpty(),
        onOpen = { key, edits ->
            selection.clear()
            onOpen(key, edits)
        },
        onAction = ask,
        onDismiss = onCloseMenu,
    )
    AnimatedVisibility(
        visible = picked != null,
        modifier =
            Modifier
                .align(Alignment.BottomCenter)
                .safeDrawingPadding()
                .padding(12.dp)
                .widthIn(max = 480.dp)
                .covered(isCovered),
        enter = fadeIn(Motion.control()) + slideInVertically(Motion.control()) { it / 2 },
        exit = fadeOut(Motion.control()) + slideOutVertically(Motion.control()) { it / 2 },
    ) {
        last?.let { shown ->
            Column(Modifier, Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
                val unsaved = shown.onlyOnPhone.takeIf { it > 0 }
                Pill(unsaved?.let { labels.count(R.plurals.unsaved_picked, it) }, isLocal = true)
                SelectionBar(shown, offersOf(shown), labels, onClear = selection::clear, onAction = ask)
            }
        }
    }
    if (trashing && picked != null) {
        TrashDialog(
            picked,
            labels,
            onConfirm = {
                trashing = false
                act(Action.TRASH)
            },
            onDismiss = { trashing = false },
        )
    }
}
