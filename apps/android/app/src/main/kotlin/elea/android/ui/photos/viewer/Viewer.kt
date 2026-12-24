package elea.android.ui.photos.viewer

import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.RectF
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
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
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.glassSource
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
import kotlinx.coroutines.launch
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.abs
import kotlin.math.roundToInt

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
    PredictiveBackHandler(enabled = !state.closing) { events ->
        try {
            events.collect { state.pullTo(Pull.of(it, state.room.width)) }
            scope.launch { state.close() }
        } catch (e: CancellationException) {
            scope.launch { state.release() }
            throw e
        }
    }

    val key = shown.key
    val subject = rememberSubject(library, key)
    val asset = (subject as? Subject.OnServer)?.asset
    var plays by retain(key) { mutableStateOf(false) }
    val live = if (shown.timeline.isLive(shown.index)) retain(key) { LivePhoto() } else null
    val look = rememberOriginalLook(library, asset, state, live)
    SideEffect { state.compare(look?.original) }
    val playback =
        when {
            live != null -> rememberPlayback(library, key, live)
            plays -> rememberPlayback(library, key)
            else -> null
        }
    val haptics = LocalHapticFeedback.current
    val tile = { grid.tileOnScreen(index) }
    val thumbnail = { photo: Shown ->
        thumbnails.arrivals.let { _ -> thumbnails[photo.key] } ?: covers.arrivals.let { _ -> covers[photo.key] }
    }

    Box(
        modifier.fillMaxSize().layout { measurable, constraints ->
            val placeable = measurable.measure(constraints)
            state.room = Size(placeable.width.toFloat(), placeable.height.toFloat())
            layout(placeable.width, placeable.height) { placeable.place(0, 0) }
        },
    ) {
        Box(Modifier.glassSource(depth = 1f)) {
            Ground(state, timeline, pager) { page ->
                val photo = shownAt(page)
                placeholders.orBlurred(photo.timeline, photo.index, thumbnail(photo))
            }
            HorizontalPager(
                pager,
                Modifier
                    .fillMaxSize()
                    // What is done to the photo covers it for a screen reader as well.
                    .then(if (state.framing == null && !state.editing) Modifier else Modifier.clearAndSetSemantics {})
                    .flies(state, tile),
                // Those next to it would only hold up the first frames of its way out of the tile.
                beyondViewportPageCount = if (state.isOpen) 1 else 0,
                pageSpacing = 32.dp,
                userScrollEnabled = state.turns,
                key = timeline::key,
            ) { page ->
                val isCurrent = page == index
                val photo = shownAt(page)
                key(photo.key) {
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
                        isCurrent = isCurrent,
                        onPlay = { plays = true },
                        // Those next to it would come into view when it shrinks.
                        Modifier
                            .drawWithContent { if (isCurrent || state.turns) drawContent() }
                            .photoGestures(
                                state,
                                scope,
                                zooms = !photo.timeline.isVideo(photo.index),
                                holdable = (live ?: look).takeIf { isCurrent },
                                haptics,
                            ) { pager.currentPageOffsetFraction != 0f },
                    ) { place ->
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
        state.framing?.let { if (asset != null) Framer(state, it, asset, library, edits, labels) }
        AnimatedVisibility(state.editing && asset != null, enter = fadeIn(), exit = fadeOut()) {
            if (asset != null) PhotoEditor(asset, library, photoEdits, labels, onClose = state::endEditing)
        }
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
    val subject by remember(library, key) {
        combine(library.asset(key), library.phone.file(key), library.sharedPicture(key)) { asset, file, picture ->
            asset?.let(Subject::OnServer)
                ?: file?.let { Subject.OnPhone(key, it) }
                ?: picture?.let(Subject::InAlbum)
        }.filterNotNull()
    }.collectAsState(null)
    // The one before may still be there for a moment.
    return subject?.takeIf {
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
private fun GridState.tileOnScreen(index: Int): Rect? =
    stage()?.takeUnless { it.moving }?.rectOf(index)?.takeIf { it.bottom > 0 && it.top < viewport.height }

/** Moves the whole page so that the photo in it is where the way to or from its [tile] has it. */
private fun Modifier.flies(
    state: ViewerState,
    tile: () -> Rect?,
): Modifier =
    drawWithContent {
        // The photo is cropped as its tile crops it.
        val box = if (state.isOpen) null else tile()?.let(state::box)
        if (box ==
            null
        ) {
            drawContent()
        } else {
            clipRect(box.left, box.top, box.right, box.bottom) { this@drawWithContent.drawContent() }
        }
    }.graphicsLayer {
        if (state.isOpen && state.pull == Pull()) return@graphicsLayer
        val from = tile()
        val (offset, scale) = fill(state.place(), state.box(from))
        transformOrigin = TransformOrigin(0f, 0f)
        translationX = offset.x
        translationY = offset.y
        scaleX = scale
        scaleY = scale
        if (from == null) alpha = state.opened
    }

private val smooth = Paint(Paint.FILTER_BITMAP_FLAG)

/** What is behind the photos: the page's colour with a glow of the photo's own. */
@Composable
private fun Ground(
    state: ViewerState,
    timeline: Timeline,
    pager: PagerState,
    glowOf: (Int) -> Bitmap?,
) {
    val colour = MaterialTheme.colorScheme.background
    Spacer(
        Modifier.fillMaxSize().drawBehind {
            val alpha = state.opened * (1 - state.pull.share)
            drawRect(colour, alpha = alpha)
            val target = RectF(0f, 0f, size.width, size.height)

            fun glow(
                page: Int,
                share: Float,
            ) {
                if (page !in 0 until timeline.size || share == 0f) return
                val image = glowOf(page) ?: return
                smooth.alpha = (share * alpha * GLOW * 255).roundToInt()
                drawContext.canvas.nativeCanvas.drawBitmap(image, null, target, smooth)
            }
            val turned = pager.currentPageOffsetFraction
            glow(pager.currentPage, 1 - abs(turned))
            glow(pager.currentPage + if (turned > 0) 1 else -1, abs(turned))
        },
    )
}

private const val GLOW = 0.35f
