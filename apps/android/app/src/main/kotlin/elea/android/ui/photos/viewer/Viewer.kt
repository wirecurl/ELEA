package elea.android.ui.photos.viewer

import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.RectF
import androidx.activity.compose.PredictiveBackHandler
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
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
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
import androidx.compose.ui.unit.dp
import elea.android.ui.components.glassSource
import elea.android.ui.photos.Action
import elea.android.ui.photos.GridState
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Placeholders
import elea.store.Change
import elea.store.Library
import elea.store.Timeline
import elea.store.TimelineView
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
    view: TimelineView,
    library: Library,
    thumbnails: ImageLoader<Bitmap>,
    labels: Labels,
    messages: SnackbarHostState,
    online: Boolean,
    onAction: (Action, Long) -> Unit,
    /** Makes a change to the photo with a key, and says so with a text. */
    onChange: (Change, Long, Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    val index = state.indexIn(timeline)
    // The last photo of the view is gone.
    if (index == null) return LaunchedEffect(state) { state.close() }

    val scope = rememberCoroutineScope()
    val placeholders = remember { Placeholders() }
    val pager = rememberPagerState(index) { timeline.size }
    SideEffect { state.aspect = timeline.ratio(index) }
    LaunchedEffect(pager, timeline) {
        // Another photo may have come before it, or it is gone and the next one takes its place.
        state.indexIn(timeline)?.let { if (it != pager.currentPage) pager.requestScrollToPage(it) }
        snapshotFlow { pager.currentPage }.collect { page ->
            if (page >= timeline.size || timeline.key(page) == state.key) return@collect
            state.turnTo(timeline, page)
            grid.reveal(page)
        }
    }
    PredictiveBackHandler(enabled = !state.closing) { events ->
        try {
            events.collect { state.pullTo(Pull.of(it, state.room.width)) }
            scope.launch { state.close() }
        } catch (e: CancellationException) {
            scope.launch { state.release() }
            throw e
        }
    }

    val key = timeline.key(index)
    var plays by retain(key) { mutableStateOf(false) }
    val live = if (timeline.isLive(index)) retain(key) { LivePhoto() } else null
    val playback =
        when {
            live != null -> rememberPlayback(library, key, live)
            plays -> rememberPlayback(library, key)
            else -> null
        }
    val haptics = LocalHapticFeedback.current
    val tile = { grid.tileOnScreen(index) }

    Box(
        modifier.fillMaxSize().layout { measurable, constraints ->
            val placeable = measurable.measure(constraints)
            state.room = Size(placeable.width.toFloat(), placeable.height.toFloat())
            layout(placeable.width, placeable.height) { placeable.place(0, 0) }
        },
    ) {
        Box(Modifier.glassSource(depth = 1f)) {
            Ground(state, timeline, pager) { page ->
                placeholders.orBlurred(timeline, page, thumbnails.arrivals.let { _ -> thumbnails[timeline.key(page)] })
            }
            HorizontalPager(
                pager,
                Modifier.fillMaxSize().flies(state, tile),
                // Those next to it would only hold up the first frames of its way out of the tile.
                beyondViewportPageCount = if (state.isOpen) 1 else 0,
                pageSpacing = 32.dp,
                userScrollEnabled = state.turns,
                key = timeline::key,
            ) { page ->
                val isCurrent = page == index
                Page(
                    state,
                    timeline,
                    page,
                    library,
                    labels,
                    online,
                    stand = {
                        thumbnails.arrivals.let { _ -> thumbnails[timeline.key(page)] ?: placeholders[timeline, page] }
                    },
                    playback = playback.takeIf { isCurrent },
                    live = live.takeIf { isCurrent },
                    isCurrent = isCurrent,
                    onPlay = { plays = true },
                    // Those next to it would come into view when it shrinks.
                    Modifier
                        .drawWithContent { if (isCurrent || state.turns) drawContent() }
                        .photoGestures(
                            state,
                            scope,
                            zooms = !timeline.isVideo(page),
                            live = live.takeIf { isCurrent },
                            haptics,
                        ) { pager.currentPageOffsetFraction != 0f },
                )
            }
        }
        ViewerBars(
            state,
            timeline,
            index,
            view,
            library,
            labels,
            messages,
            playback,
            live,
            onAction,
            onChange = { change, done -> onChange(change, key, done) },
        )
    }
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
