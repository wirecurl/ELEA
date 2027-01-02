package elea.android.ui.photos.viewer

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import elea.android.R
import elea.android.ui.components.covered
import elea.android.ui.corrections.CorrectionEdits
import elea.android.ui.people.PeopleEdits
import elea.android.ui.photos.Action
import elea.android.ui.photos.GridState
import elea.android.ui.photos.Labels
import elea.android.ui.photos.PhotoSource
import elea.android.ui.photos.Placeholders
import elea.android.ui.photos.edit.PhotoEditor
import elea.android.ui.photos.edit.PhotoEdits
import elea.android.ui.photos.rememberCovers
import elea.android.ui.photos.text.CodeDialog
import elea.android.ui.photos.text.PlacedCode
import elea.android.ui.photos.text.SystemLetters
import elea.android.ui.photos.text.TextActions
import elea.android.ui.photos.text.TextOnPhoto
import elea.android.ui.photos.text.TextSelection
import elea.android.ui.photos.text.TextShelf
import elea.android.ui.photos.text.TextShelves
import elea.android.ui.photos.text.TextSlack
import elea.android.ui.photos.text.codeAt
import elea.android.ui.photos.text.linkAt
import elea.android.ui.photos.text.onPhoto
import elea.android.ui.photos.text.placedOn
import elea.android.ui.photos.text.rememberPhotoText
import elea.android.ui.photos.text.rememberTextActions
import elea.android.ui.photos.text.wordAt
import elea.android.ui.photos.trim.TrimEditor
import elea.android.ui.photos.versions.DrawsVersions
import elea.android.ui.photos.versions.VersionLook
import elea.android.ui.photos.versions.VersionStrip
import elea.android.ui.photos.versions.fileSize
import elea.android.ui.photos.versions.shownEdit
import elea.android.ui.photos.versions.statesOf
import elea.store.Asset
import elea.store.Change
import elea.store.Library
import elea.store.PhoneFile
import elea.store.SharedPicture
import elea.store.Stack
import elea.store.Timeline
import elea.store.TimelineView
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.flatMapLatest
import kotlinx.coroutines.flow.map

/**
 * Shows one photo or video of [timeline] over the [grid] it came out of, and those next to it when it is swiped. The
 * grid below follows, so that the photo goes back into its tile.
 */
@Composable
internal fun Viewer(
    state: ViewerState,
    grid: GridState,
    timeline: Timeline,
    photos: PhotoSource,
    labels: Labels,
    messages: SnackbarHostState,
    edits: PeopleEdits,
    corrections: CorrectionEdits,
    photoEdits: PhotoEdits,
    online: Boolean,
    onAction: (Action, Long, Timeline) -> Unit,
    /** Makes a change to the photo with a key, and says so with a text. */
    onChange: (Change, Long, Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val library = photos.library
    val thumbnails = photos.images
    val index = state.indexIn(timeline)
    // The last photo of the view is gone.
    if (index == null) return LaunchedEffect(state) { state.close() }

    val scope = rememberCoroutineScope()
    val placeholders = remember { Placeholders() }
    val covers = rememberCovers(library)
    val pager = rememberPagerState(index) { timeline.size }
    val stack = rememberStack(photos, state)
    val shown = stack?.let { Shown(it.photos, it.photos.indexOf(it.current)) } ?: Shown(timeline, index)
    val latest by rememberUpdatedState(shown)
    // The photo of a stack that is being turned away from, which must not change under the finger.
    var left: Left? by remember { mutableStateOf(null) }
    val shownAt = { page: Int ->
        if (page == index) shown else left?.takeIf { it.entry == timeline.key(page) }?.shown ?: Shown(timeline, page)
    }
    SideEffect { state.aspect = shown.timeline.ratio(shown.index) }
    LaunchedEffect(pager, timeline) {
        // Another photo may have come before it, or it is gone and the next one takes its place.
        state.indexIn(timeline)?.let { if (it != pager.currentPage) pager.requestScrollToPage(it) }
        snapshotFlow { pager.currentPage }.collect { page ->
            val entry = state.entry
            if (page >= timeline.size || timeline.key(page) == entry) return@collect
            val back = left?.takeIf { it.entry == timeline.key(page) }
            left = if (entry != null && latest.timeline !== timeline) Left(entry, latest) else null
            state.turnTo(timeline, page)
            back?.let { state.turnWithin(it.shown.key) }
            grid.reveal(page)
        }
    }
    LaunchedEffect(pager.settledPage) { left = null }
    BackCloses(state)

    val key = shown.key
    val subject = rememberSubject(library, key)
    val asset = (subject as? Subject.OnServer)?.asset
    var plays by retain(key) { mutableStateOf(false) }
    val live = if (shown.timeline.isLive(shown.index)) retain(key) { LivePhoto() } else null
    val look = rememberOriginalLook(library, asset, state, live)
    val shelves =
        retain(library) {
            TextShelves(
                lines = TextShelf { library.text(it.key, it.find, it.isOriginal) },
                codes = TextShelf { library.codes(it.key, it.isOriginal) },
            )
        }
    val text = rememberPhotoText(shelves, asset, photos.find, state.isOpen, online, showsOriginal = look?.shown != null)
    val textActions = rememberTextActions(messages)
    // What the code says that was tapped.
    var said by rememberSaveable(key) { mutableStateOf<String?>(null) }
    val states = remember(asset) { asset?.let { statesOf(it.edit, it.versions) }.orEmpty() }
    val versions = asset?.takeUnless { it.isVideo }?.let { retain(key) { VersionLook() } }
    if (versions != null) DrawsVersions(versions, library, asset, states, state.versions)
    if (state.versions) LaunchedEffect(live) { live?.stop() }
    SideEffect {
        val version = versions?.comparison(asset.fileSize, asset.shownEdit)
        state.compare(look?.original ?: version)
    }
    val playback =
        when {
            live != null -> rememberPlayback(LibraryVideo(library, key), live)
            plays -> rememberPlayback(LibraryVideo(library, key), original = state.playsOriginal(key))
            else -> null
        }
    if (live == null && playback != null) LaunchedEffect(playback, playback.phase) { playback.lookForOriginal() }
    // Under the editor it would go on with its sound.
    if (state.editing) LaunchedEffect(playback) { playback?.pause() }
    val haptics = LocalHapticFeedback.current
    val tile = { grid.tileOnScreen(index) }
    val thumbnail = { photo: Shown ->
        thumbnails.arrivals.let { _ -> thumbnails[photo.key] } ?: covers.arrivals.let { _ -> covers[photo.key] }
    }

    Box(modifier.fillMaxSize().measures(state)) {
        PhotoPager(
            state,
            timeline,
            pager,
            tile,
            glowOf = { page ->
                val photo = shownAt(page)
                placeholders.orBlurred(photo.timeline, photo.index, thumbnail(photo))
            },
            Modifier.covered(state.framing != null || state.editing),
        ) { page ->
            val isCurrent = page == index
            val photo = shownAt(page)
            key(photo.key) {
                val lines = if (isCurrent) text?.lines.orEmpty() else shelves.lines.of(photo.key)
                val found = if (isCurrent) text?.codes.orEmpty() else shelves.codes.of(photo.key)
                val aspect = look?.original?.aspect?.takeIf { isCurrent } ?: photo.timeline.ratio(photo.index)
                val selection = remember(lines, aspect) { TextSelection(lines.placedOn(aspect), SystemLetters) }
                val codes = remember(found, aspect) { found.placedOn(aspect) }
                val slack = with(LocalDensity.current) { TextSlack.toPx() }
                val touch =
                    remember(selection, codes, textActions, slack) {
                        TouchedText(selection, codes, state, textActions, slack) { said = it }
                    }
                if (isCurrent) SelectionHidesBars(state, selection)
                Page(
                    state,
                    photo.timeline,
                    photo.index,
                    library,
                    labels,
                    online,
                    stand = { thumbnail(photo) ?: placeholders[photo.timeline, photo.index] },
                    playback = playback.takeIf { isCurrent },
                    live = live.takeIf { isCurrent },
                    look = look.takeIf { isCurrent },
                    version = versions.takeIf { isCurrent },
                    isCurrent = isCurrent,
                    onPlay = { plays = true },
                    // Those next to it would come into view when it shrinks.
                    Modifier
                        .drawWithContent { if (isCurrent || state.turns) drawContent() }
                        .photoGestures(
                            state,
                            scope,
                            zooms = !photo.timeline.isVideo(photo.index),
                            holdable =
                                when {
                                    !isCurrent -> null
                                    state.versions -> look?.takeIf { it.exists }
                                    else -> live ?: look
                                },
                            haptics,
                            text = { touch.takeIf { isCurrent && state.showsText && live?.plays != true } },
                        ) { pager.currentPageOffsetFraction != 0f },
                ) { place ->
                    val isWritten = lines.isNotEmpty() || codes.isNotEmpty()
                    AnimatedVisibility(
                        isWritten && (state.showsText || state.showsFound) &&
                            (!isCurrent || live?.plays != true),
                        enter = fadeIn(),
                        // Another picture has its text elsewhere.
                        exit = if (isWritten) fadeOut() else ExitTransition.None,
                    ) {
                        // It stays as it is while it goes.
                        val isReadable = remember { mutableStateOf(state.text == true) }
                        if (state.showsText || state.showsFound) SideEffect { isReadable.value = state.text == true }
                        TextOnPhoto(selection, codes, place, isReadable.value, textActions) { said = it }
                    }
                    AnimatedVisibility(
                        state.showsFaces && !photo.timeline.isVideo(photo.index) && look?.shown == null,
                        enter = fadeIn(),
                        // The original may be cut otherwise, so they are nowhere on it.
                        exit = if (look?.shown == null) fadeOut() else ExitTransition.None,
                    ) {
                        FaceTags(
                            state,
                            library,
                            photo.key,
                            photo.timeline.isShared(photo.index),
                            isCurrent,
                            edits,
                            labels,
                            place,
                            onMove =
                                if (photos.view == TimelineView.TRASH || asset?.isRedrawn == true) {
                                    null
                                } else {
                                    state::frame
                                },
                        )
                    }
                }
            }
        }
        ViewerBars(
            state,
            shown,
            subject,
            photos,
            labels,
            messages,
            edits,
            corrections,
            playback,
            live,
            look,
            text,
            textActions,
            versions =
                if (state.versions && versions != null) {
                    {
                        VersionStrip(
                            asset,
                            states,
                            versions,
                            library,
                            photoEdits,
                            labels,
                            isShared = shown.timeline.isShared(shown.index),
                            onClose = state::endVersions,
                        )
                    }
                } else {
                    null
                },
            versionNote = versions?.note,
            onAction = { action -> onAction(action, key, shown.timeline) },
            onChange = { change, done -> onChange(change, key, done) },
        ) {
            if (stack != null && stack.photos.size > 1) {
                StackStrip(
                    stack,
                    covers,
                    labels,
                    onShow = state::turnWithin,
                    onMakeKeyPhoto = { onChange(Change.MAKE_KEY_PHOTO, key, R.string.viewer_key_photo_set) },
                )
            }
        }
        said?.let { CodeDialog(it, textActions) { said = null } }
        state.framing?.let { if (asset != null) Framer(state, it, asset, library, edits, labels) }
        AnimatedVisibility(state.editing && asset != null, enter = fadeIn(), exit = fadeOut()) {
            when {
                asset == null -> Unit
                asset.isVideo -> TrimEditor(asset, library, photoEdits, labels, onClose = state::endEditing)
                else -> PhotoEditor(asset, library, photoEdits, labels, onClose = state::endEditing)
            }
        }
    }
}

/** Hides the bars of [state] for as long as something of the text is selected. */
@Composable
private fun SelectionHidesBars(
    state: ViewerState,
    selection: TextSelection,
) {
    LaunchedEffect(state, selection) {
        try {
            snapshotFlow { state.showsText && selection.selected != null }.collect { state.selects = it }
        } finally {
            state.selects = false
        }
    }
    // Put away or left for another photo, nothing of it stays selected.
    LaunchedEffect(selection, state.showsText) { if (!state.showsText) selection.clear() }
    DisposableEffect(selection) { onDispose { selection.clear() } }
}

/**
 * The text and the [codes] of a photo as the viewer's [state] shows them, under a finger that means what is closer than
 * [slack].
 */
private class TouchedText(
    private val selection: TextSelection,
    private val codes: List<PlacedCode>,
    private val state: ViewerState,
    private val actions: TextActions,
    private val slack: Float,
    private val onCode: (String) -> Unit,
) : TextTouch {
    override fun isOnWord(point: Offset) =
        state.place().let { selection.lines.wordAt(it.onPhoto(point), slack / it.width) } != null

    override fun tap(point: Offset): Boolean {
        val place = state.place()
        val (at, near) = place.onPhoto(point) to slack / place.width
        val link = selection.lines.linkAt(at, near)
        val code = codes.codeAt(at, near)
        when {
            selection.selected != null -> selection.clear()
            code != null -> onCode(code.text)
            link != null -> actions.open(link)
            else -> return false
        }
        return true
    }
}

/** What the viewer shows, as far as it is known. */
internal sealed interface Subject {
    data class OnServer(
        val asset: Asset,
    ) : Subject

    data class OnPhone(
        val key: Long,
        val file: PhoneFile,
    ) : Subject

    /** Seen through an album of others alone. */
    data class InAlbum(
        val picture: SharedPicture,
    ) : Subject
}

/** What the photo with this [key] is, also while a file becomes an asset of the server. */
@Composable
private fun rememberSubject(
    library: Library,
    key: Long,
): Subject? {
    // There at once after the phone was turned: what the editor retains would be gone without it.
    var last by retain(library) { mutableStateOf<Subject?>(null) }
    LaunchedEffect(library, key) {
        combine(library.asset(key), library.phone.file(key), library.sharedPicture(key)) { asset, file, picture ->
            asset?.let(Subject::OnServer)
                ?: file?.let { Subject.OnPhone(key, it) }
                ?: picture?.let(Subject::InAlbum)
        }.filterNotNull().collect { last = it }
    }
    // The one before may still be there for a moment.
    return last?.takeIf {
        key ==
            when (it) {
                is Subject.OnServer -> it.asset.key
                is Subject.OnPhone -> it.key
                is Subject.InAlbum -> it.picture.key
            }
    }
}

/** A photo or video at an [index] of a [timeline], which is that of the view or of a stack in it. */
internal class Shown(
    val timeline: Timeline,
    val index: Int,
) {
    val key: Long get() = timeline.key(index)
}

/** What was [shown] of the stack that [entry] stands for. */
private class Left(
    val entry: Long,
    val shown: Shown,
)

/** The stack of the photo that is shown, whose place another one of it takes when it is gone; null without one. */
@OptIn(ExperimentalCoroutinesApi::class)
@Composable
private fun rememberStack(
    photos: PhotoSource,
    state: ViewerState,
): Stack? {
    val answer by remember(photos, state) {
        snapshotFlow { state.key }
            .filterNotNull()
            .flatMapLatest { key -> photos.stack(key).map { key to it } }
    }.collectAsState(null)
    val (asked, stack) = answer ?: return null
    val key = state.key
    LaunchedEffect(stack) { if (stack != null && asked == state.key) state.turnWithin(stack.current) }
    if (stack == null || key == null) return null
    // Until the answer for the photo turned to is there, the stack it was in before knows it as well.
    val current = if (asked == key) stack.current else key.takeIf { stack.photos.indexOf(it) >= 0 } ?: return null
    return if (current == stack.current) stack else Stack(stack.photos, stack.keyPhoto, current)
}

/** The tile on the screen that the viewer's photo goes out of and into; null when it is not there. */
internal fun GridState.tileOnScreen(index: Int): Rect? =
    stage()?.takeUnless { it.moving }?.rectOf(index)?.takeIf { it.bottom > 0 && it.top < viewport.height }
