package elea.android.ui.photos

import android.graphics.Bitmap
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.overscroll
import androidx.compose.foundation.rememberOverscrollEffect
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.isTraversalGroup
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.traversalIndex
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import elea.android.ui.theme.EleaTheme
import elea.store.Timeline
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest

/**
 * The timeline's photos by month, from edge to edge; [contentPadding] is what floats over them, of which only
 * the [bar] is left at the top once they are scrolled. The [lead] stands above the newest ones and scrolls with them.
 * [absent] is the one that is out in the viewer.
 * [notes] say by which text some of them were found, by their keys.
 * [marksShared] tells those in the shared library from the user's own, and [onMenu] opens the menu of one where there is
 * one.
 */
@Composable
internal fun PhotoGrid(
    state: GridState,
    images: ImageLoader<Bitmap>,
    selection: Selection,
    labels: Labels,
    absent: () -> Long?,
    marksShared: Boolean,
    onOpen: (Long) -> Unit,
    onMenu: ((MenuAt) -> Unit)?,
    modifier: Modifier = Modifier,
    contentPadding: PaddingValues = PaddingValues(),
    bar: Dp = 0.dp,
    notes: Map<Long, FoundNote> = emptyMap(),
    lead: @Composable () -> Unit = {},
) {
    val density = LocalDensity.current
    val context = LocalContext.current
    val haptics = LocalHapticFeedback.current
    val scope = rememberCoroutineScope()
    val open by rememberUpdatedState(onOpen)
    val menu by rememberUpdatedState(onMenu)
    val measurer = rememberTextMeasurer(cacheSize = 0)
    val colours = MaterialTheme.colorScheme
    val typography = MaterialTheme.typography
    val found = EleaTheme.colors.found
    val painter =
        remember(context, density, measurer, labels, colours, typography, found) {
            GridPainter(context, density, measurer, labels, colours, typography, found)
        }
    val gestures =
        remember(state, selection, haptics) {
            TileGestures(scope, state, selection, haptics, { open(it) }, { menu?.invoke(it) })
        }
    val overscroll = rememberOverscrollEffect()

    LaunchedEffect(state, images, density) { loadVisible(state, images, density) }
    LaunchedEffect(state) {
        snapshotFlow { Triple(state.timeline, state.viewport, state.level) }.collectLatest { state.prepare() }
    }

    WithLead(
        state,
        lead,
        contentPadding,
        bar,
        modifier
            .pointerInput(state) { detectPinch(scope, state) }
            .overscroll(overscroll)
            .scrollable(state, Orientation.Vertical, overscroll, reverseDirection = true)
            .gridSemantics(state),
    ) {
        Spacer(
            Modifier
                .fillMaxSize()
                .pointerInput(gestures) { with(gestures) { detect() } }
                .drawBehind {
                    val timeline = state.timeline ?: return@drawBehind
                    val stage = state.stage() ?: return@drawBehind
                    // Draws again when an image arrives.
                    images.arrivals
                    with(painter) { draw(stage, timeline, images, selection, absent(), marksShared, notes) }
                },
        )
        GridNodes(state, selection, labels, notes, onOpen = { open(it) }, onMenu = onMenu)
    }
}

/**
 * The [photos] with the [lead] above them. Tells the grid its room while it is laid out, so that the same frame draws
 * the photos at their place.
 */
@Composable
private fun WithLead(
    state: GridState,
    lead: @Composable () -> Unit,
    padding: PaddingValues,
    bar: Dp,
    modifier: Modifier,
    photos: @Composable () -> Unit,
) = Layout(listOf(photos, { ReadFirst(lead) }), modifier) { (photoNodes, leadNodes), constraints ->
    val size = IntSize(constraints.maxWidth, constraints.maxHeight)
    val above = leadNodes.single().measure(Constraints(maxWidth = size.width))
    val top = padding.calculateTopPadding().roundToPx()
    val viewport =
        Viewport(
            width = size.width,
            height = size.height,
            density = density,
            fontScale = fontScale,
            left = padding.calculateLeftPadding(layoutDirection).roundToPx(),
            right = padding.calculateRightPadding(layoutDirection).roundToPx(),
            top = top + above.height,
            bottom = padding.calculateBottomPadding().roundToPx(),
            bar = bar.roundToPx(),
        )
    // What the grid reads meanwhile is no reason to lay out again.
    Snapshot.withoutReadObservation { state.resize(viewport) }
    val grid = photoNodes.map { it.measure(Constraints.fixed(size.width, size.height)) }
    layout(size.width, size.height) {
        grid.forEach { it.place(0, 0) }
        // Read in the layer, scrolling neither composes nor lays out anything.
        above.placeWithLayer(0, top) { translationY = -state.offset.toFloat() }
    }
}

/** Lets a screen reader come to [content] before the photos below it. */
@Composable
private fun ReadFirst(content: @Composable () -> Unit) =
    Box(
        Modifier.semantics {
            isTraversalGroup = true
            traversalIndex = -1f
        },
    ) { content() }

/** The part of the timeline to load images for. */
private data class Look(
    val timeline: Timeline,
    val level: Int,
    val tiles: IntRange,
    val fast: Boolean,
)

/** Loads the images of the tiles on screen, then of those the user scrolls towards, then of those left behind. */
private suspend fun loadVisible(
    state: GridState,
    images: ImageLoader<Bitmap>,
    density: Density,
) {
    snapshotFlow {
        val timeline = state.timeline
        val stage = state.stage()
        if (timeline == null || stage == null ||
            stage.moving
        ) {
            null
        } else {
            Look(timeline, state.level, stage.tiles(), state.fast)
        }
    }.collectLatest { look ->
        val stage = state.stage()
        if (look == null || stage == null) return@collectLatest
        val cell = stage.cell()
        val height = state.viewport.height.toFloat()
        val (above, below) = if (state.onwards) height / 2 to height else height to height / 2
        val reach = stage.tiles(above, below)
        val before = (reach.first until look.tiles.first).reversed()
        val after = look.tiles.last + 1..reach.last
        val order = look.tiles + if (state.onwards) after + before else before + after
        val wanted =
            Wanted(
                keys = LongArray(order.size) { look.timeline.key(order[it]) },
                versions = IntArray(order.size) { look.timeline.version(order[it]) },
                pixels = SIZES.firstOrNull { it >= cell } ?: SIZES.last(),
            )
        val fetches = cell >= with(density) { FETCHED_FROM.toPx() }
        images.want(wanted, fetch = fetches && !look.fast)
        if (fetches && look.fast) {
            delay(RESTS_MS)
            images.want(wanted, fetch = true)
        }
    }
}

/** Sizes to decode images at, so that the same ones serve cells of about the same size. */
private val SIZES = listOf(32, 64, 128, 256, 512)

/** Smaller cells show images only if the phone has them: a screen would ask the server for a thousand. */
private val FETCHED_FROM = 24.dp

/** How long nothing may move until photos that flew past are asked for. */
private const val RESTS_MS = 150L
