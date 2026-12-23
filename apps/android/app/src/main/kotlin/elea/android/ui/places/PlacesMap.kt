package elea.android.ui.places

import android.graphics.Bitmap
import androidx.annotation.DrawableRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculateCentroidSize
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.ColorMatrix
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.input.pointer.util.addPointerInputChange
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.round
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.photos.CoverImage
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.Labels
import elea.android.ui.photos.wantCovers
import elea.store.PlaceSummary
import elea.store.Tile
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.abs

private val PinSize = 56.dp

/** What moves slower than this, in a second, when the finger lets go was not thrown. */
private val SlowestFling = 50.dp

/** The places on OpenStreetMap; places whose markers would overlap share one, which goes closer until they part. */
@Composable
internal fun PlacesMap(
    state: MapState,
    tiles: Tiles,
    covers: ImageLoader<Bitmap>,
    labels: Labels,
    onOpen: (PlaceSummary) -> Unit,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val label = stringResource(R.string.places_map_label)
    val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    LaunchedEffect(state, tiles) {
        snapshotFlow { state.frame.tiles(state.view).map { it.tile } }.collect { tiles.want(it) }
    }
    val inView by remember(state) { derivedStateOf { state.clusters.filter { state.shows(it) } } }
    val pixels = with(LocalDensity.current) { PinSize.roundToPx() }
    LaunchedEffect(covers, inView, pixels) { covers.wantCovers(inView.map { it.lead.cover }, pixels) }

    Box(
        modifier
            .clipToBounds()
            .givesRoom(state)
            .semantics { contentDescription = label }
            .pointerInput(state) { detectMoves(scope, state) }
            .pointerInput(state) {
                detectTapGestures(onDoubleTap = { point -> scope.launch { state.zoomBy(1, point) } })
            },
    ) {
        Canvas(Modifier.fillMaxSize()) {
            // Draws again when a tile arrives.
            tiles.arrivals
            val colours = if (dark) Dimmed else null
            state.frame.tiles(state.view).forEach { if (drawTile(it, tiles, colours)) drawBeyond(it, colours) }
        }
        inView.forEach { cluster ->
            key(cluster.key) {
                Pin(
                    cluster,
                    covers,
                    labels,
                    Modifier.offset {
                        val corner = Offset(PinSize.toPx(), PinSize.toPx()) / 2f
                        (state.frame.place(state.view, cluster.point) - corner).round()
                    },
                ) { scope.launch { if (!state.part(cluster)) onOpen(cluster.lead) } }
            }
        }
        val sides = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)
        Column(
            Modifier.align(Alignment.TopEnd).windowInsetsPadding(sides).padding(12.dp),
            Arrangement.spacedBy(8.dp),
        ) {
            ZoomButton(R.drawable.lucide_plus, stringResource(R.string.places_map_zoom_in), state.canZoomIn) {
                scope.launch { state.zoomBy(1) }
            }
            ZoomButton(R.drawable.lucide_minus, stringResource(R.string.places_map_zoom_out), state.canZoomOut) {
                scope.launch { state.zoomBy(-1) }
            }
        }
    }
}

/** Whether the marker of [cluster] is on the screen, at least with an edge. */
private fun MapState.shows(cluster: Cluster): Boolean {
    val reach = PinSize.value * frame.density
    val at = frame.place(view, cluster.point)
    return at.x > -reach && at.y > -reach && at.x < frame.width + reach && at.y < frame.height + reach
}

/** Tells the map its size while it is laid out, so that the same frame draws it. */
private fun Modifier.givesRoom(state: MapState) =
    layout { measurable, constraints ->
        val placeable = measurable.measure(constraints)
        state.frame = MapFrame(placeable.width, placeable.height, density)
        layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }

/** Moves the map with one finger, which can throw it, and enlarges it with two. */
private suspend fun PointerInputScope.detectMoves(
    scope: CoroutineScope,
    state: MapState,
) = awaitEachGesture {
    awaitFirstDown(requireUnconsumed = false)
    scope.launch { state.hold() }
    val speed = VelocityTracker()
    var moving = false
    var way = Offset.Zero
    var enlarged = 1f
    do {
        val event = awaitPointerEvent()
        val centre = event.calculateCentroid(useCurrent = false)
        if (!moving && centre.isSpecified) {
            way += event.calculatePan()
            enlarged *= event.calculateZoom()
            val spread = abs(1 - enlarged) * event.calculateCentroidSize(useCurrent = false)
            moving = maxOf(way.getDistance(), spread) > viewConfiguration.touchSlop
        }
        val fingers = event.changes.filter { it.pressed }
        fingers.singleOrNull()?.let(speed::addPointerInputChange)
        if (fingers.size > 1) speed.resetTracking()
        if (moving) {
            if (centre.isSpecified) state.pinch(centre, event.calculatePan(), event.calculateZoom())
            event.changes.forEach { it.consume() }
        }
    } while (fingers.isNotEmpty())
    val velocity = speed.calculateVelocity().let { Offset(it.x, it.y) }
    if (moving && velocity.getDistance() > SlowestFling.toPx()) scope.launch { state.fling(velocity, this@detectMoves) }
}

/** The colours of a tile in the dark theme, which are too bright for it. */
private val Dimmed: ColorFilter =
    ColorFilter.colorMatrix(
        ColorMatrix().apply {
            setToSaturation(0.75f)
            // Brightness 0.8 and then contrast 1.1 around the middle, as the web app has them.
            val scale = 0.8f * 1.1f
            val shift = 255 * (1 - 1.1f) / 2
            for (row in 0 until 3) {
                for (column in 0 until 3) this[row, column] *= scale
                this[row, 4] = shift
            }
        },
    )

/** The colours OpenStreetMap's tiles have at the northern and the southern edge of the map: the sea and Antarctica. */
private val Sea = Color(0xffaad3df)
private val Land = Color(0xfff2efe9)

/** Continues a tile at the northern or southern edge of the map up to the edge of the screen. */
private fun DrawScope.drawBeyond(
    placed: PlacedTile,
    colours: ColorFilter?,
) {
    val left = placed.left.toFloat()
    val width = (placed.right - placed.left).toFloat()
    if (placed.tile.y == 0 && placed.top > 0) {
        drawRect(Sea, Offset(left, 0f), Size(width, placed.top.toFloat()), colorFilter = colours)
    }
    if (placed.tile.y == (1 shl placed.tile.z) - 1 && placed.bottom < size.height) {
        val top = placed.bottom.toFloat()
        drawRect(Land, Offset(left, top), Size(width, size.height - top), colorFilter = colours)
    }
}

/** Draws a tile, or in its place what is there of the levels above and below. False when there is nothing. */
private fun DrawScope.drawTile(
    placed: PlacedTile,
    tiles: Tiles,
    colours: ColorFilter?,
): Boolean {
    val tile = placed.tile
    val area = IntSize(placed.right - placed.left, placed.bottom - placed.top)
    val corner = IntOffset(placed.left, placed.top)
    tiles[tile]?.let {
        drawImage(it.asImageBitmap(), dstOffset = corner, dstSize = area, colorFilter = colours)
        return true
    }
    var drawn = false
    for (levels in 1..minOf(tile.z, STAND_INS)) {
        val above = tiles[Tile(tile.z - levels, tile.x shr levels, tile.y shr levels)] ?: continue
        val side = TILE_PIXELS shr levels
        val within = (1 shl levels) - 1
        val from = IntOffset((tile.x and within) * side, (tile.y and within) * side)
        drawImage(above.asImageBitmap(), from, IntSize(side, side), corner, area, colorFilter = colours)
        drawn = true
        break
    }
    if (tile.z == Tile.MAX_ZOOM) return drawn
    for (quarter in 0 until 4) {
        val (right, down) = (quarter and 1) to (quarter shr 1)
        val below = tiles[Tile(tile.z + 1, tile.x * 2 + right, tile.y * 2 + down)] ?: continue
        val start = IntOffset(area.width * right / 2, area.height * down / 2)
        val end = IntOffset(area.width * (right + 1) / 2, area.height * (down + 1) / 2)
        drawImage(
            below.asImageBitmap(),
            dstOffset = corner + start,
            dstSize = IntSize(end.x - start.x, end.y - start.y),
            colorFilter = colours,
        )
        drawn = true
    }
    return drawn
}

/** How many levels up to look for a tile to stand in, whose pixels grow twice as large with each. */
private const val STAND_INS = 5

@Composable
private fun Pin(
    cluster: Cluster,
    covers: ImageLoader<Bitmap>,
    labels: Labels,
    modifier: Modifier,
    onClick: () -> Unit,
) {
    val count = labels.number(cluster.count)
    val label =
        labels.names(cluster.places.map { it.place.city }) + " · " +
            labels.count(R.plurals.timeline_count, cluster.count)
    Box(
        modifier.size(PinSize).clearAndSetSemantics {
            contentDescription = label
            role = Role.Button
            onClick {
                onClick()
                true
            }
        },
    ) {
        Surface(
            onClick,
            Modifier.fillMaxSize(),
            shape = RoundedCornerShape(14.dp),
            color = MaterialTheme.colorScheme.surfaceContainer,
            shadowElevation = 4.dp,
        ) {
            CoverImage(cluster.lead.cover, covers, Modifier.fillMaxSize().padding(2.dp).clip(RoundedCornerShape(12.dp)))
        }
        Text(
            count,
            Modifier
                .align(Alignment.TopEnd)
                .offset(8.dp, (-8).dp)
                .background(MaterialTheme.colorScheme.primary, CircleShape)
                .padding(horizontal = 7.dp, vertical = 2.dp),
            color = MaterialTheme.colorScheme.onPrimary,
            maxLines = 1,
            style = MaterialTheme.typography.labelMedium,
        )
    }
}

@Composable
private fun ZoomButton(
    @DrawableRes icon: Int,
    label: String,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    Surface(shape = CircleShape, shadowElevation = 4.dp) {
        FilledIconButton(
            onClick,
            enabled = enabled,
            colors =
                IconButtonDefaults.filledIconButtonColors(
                    containerColor = MaterialTheme.colorScheme.surfaceContainer,
                    contentColor = MaterialTheme.colorScheme.onSurface,
                    disabledContainerColor = MaterialTheme.colorScheme.surfaceContainer,
                ),
        ) { EleaIcon(icon, label) }
    }
}
