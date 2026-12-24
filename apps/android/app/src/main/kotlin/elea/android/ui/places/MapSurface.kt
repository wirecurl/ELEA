package elea.android.ui.places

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
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.mandatorySystemGestures
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.FilledIconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ColorFilter
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Named
import elea.android.ui.components.ThrowSpeed
import elea.store.Tile
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.abs

/** What moves slower than this, in a second, when the finger lets go was not thrown. */
private val SlowestFling = 50.dp

/**
 * The map of OpenStreetMap as [state] shows it, called [label] by a screen reader, with [content] above its tiles, and
 * above that the buttons that enlarge it and at the bottom whose it is, [corner] across from it and [notice] over both.
 * [onTap] gets the point of a tap.
 */
@Composable
internal fun MapSurface(
    state: MapState,
    tiles: Tiles,
    label: String,
    modifier: Modifier = Modifier,
    onTap: ((Offset) -> Unit)? = null,
    notice: @Composable () -> Unit = {},
    corner: @Composable () -> Unit = {},
    content: @Composable BoxScope.() -> Unit,
) {
    val scope = rememberCoroutineScope()
    val dark = MaterialTheme.colorScheme.background.luminance() < 0.5f
    val tapped by rememberUpdatedState(onTap)
    LaunchedEffect(state, tiles) {
        snapshotFlow { state.frame.tiles(state.view).map { it.tile } }.collect { tiles.want(it) }
    }
    Box(
        modifier
            .clipToBounds()
            .givesRoom(state)
            .semantics { contentDescription = label }
            .pointerInput(state) { detectMoves(scope, state) }
            .pointerInput(state) {
                detectTapGestures(
                    onDoubleTap = { point -> scope.launch { state.zoomBy(1, point) } },
                    onTap = { point -> tapped?.invoke(point) },
                )
            },
    ) {
        Canvas(Modifier.fillMaxSize()) {
            // Draws again when a tile arrives.
            tiles.arrivals
            val colours = if (dark) Dimmed else Quiet
            state.frame.tiles(state.view).forEach { if (drawTile(it, tiles, colours)) drawBeyond(it, colours) }
        }
        content()
        MapFoot(state.isMoved, notice, corner, Modifier.align(Alignment.BottomCenter))
        val sides = WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal)
        Column(
            Modifier.align(Alignment.TopEnd).windowInsetsPadding(sides).padding(12.dp),
            Arrangement.spacedBy(8.dp),
        ) {
            MapButton(R.drawable.lucide_plus, stringResource(R.string.places_map_zoom_in), state.canZoomIn) {
                scope.launch { state.zoomBy(1) }
            }
            MapButton(R.drawable.lucide_minus, stringResource(R.string.places_map_zoom_out), state.canZoomOut) {
                scope.launch { state.zoomBy(-1) }
            }
        }
    }
}

/** What the bottom of the map says, away from where the system takes swipes. */
@Composable
private fun MapFoot(
    moved: Boolean,
    notice: @Composable () -> Unit,
    corner: @Composable () -> Unit,
    modifier: Modifier,
) {
    val insets = WindowInsets.safeDrawing.union(WindowInsets.mandatorySystemGestures)
    Column(
        modifier
            .fillMaxWidth()
            .windowInsetsPadding(insets.only(WindowInsetsSides.Horizontal + WindowInsetsSides.Bottom))
            .padding(horizontal = 12.dp),
    ) {
        Box(Modifier.align(Alignment.CenterHorizontally)) { notice() }
        Row(verticalAlignment = Alignment.Bottom) {
            Box(Modifier.weight(1f)) { corner() }
            MapCredit(short = moved)
        }
    }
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
    val speed = ThrowSpeed()
    var moving = false
    var way = Offset.Zero
    var enlarged = 1f
    do {
        val event = awaitPointerEvent()
        // Something on the map is being dragged.
        if (!moving && event.changes.any { it.pressed && it.previousPressed && it.isConsumed }) return@awaitEachGesture
        val centre = event.calculateCentroid(useCurrent = false)
        if (!moving && centre.isSpecified) {
            way += event.calculatePan()
            enlarged *= event.calculateZoom()
            val spread = abs(1 - enlarged) * event.calculateCentroidSize(useCurrent = false)
            moving = maxOf(way.getDistance(), spread) > viewConfiguration.touchSlop
        }
        speed.follow(event)
        if (moving) {
            if (centre.isSpecified) state.pinch(centre, event.calculatePan(), event.calculateZoom())
            event.changes.forEach { it.consume() }
        }
    } while (event.changes.any { it.pressed })
    val velocity = speed.velocity(viewConfiguration.maximumFlingVelocity)
    if (moving && velocity.getDistance() > SlowestFling.toPx()) scope.launch { state.fling(velocity, this@detectMoves) }
}

private val Quiet = ColorFilter.colorMatrix(tileColours(dark = false))
private val Dimmed = ColorFilter.colorMatrix(tileColours(dark = true))

/** The colours OpenStreetMap's tiles have at the northern and the southern edge of the map: the sea and Antarctica. */
private val Sea = Color(0xffaad3df)
private val Land = Color(0xfff2efe9)

/** Continues a tile at the northern or southern edge of the map up to the edge of the screen. */
private fun DrawScope.drawBeyond(
    placed: PlacedTile,
    colours: ColorFilter,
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
    colours: ColorFilter,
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
internal fun MapButton(
    @DrawableRes icon: Int,
    label: String,
    enabled: Boolean,
    onClick: () -> Unit,
) {
    Named(label) {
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
}
