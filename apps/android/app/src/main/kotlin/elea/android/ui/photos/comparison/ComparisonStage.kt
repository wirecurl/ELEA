package elea.android.ui.photos.comparison

import android.graphics.Bitmap
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Named
import elea.android.ui.components.ThrowSpeed
import elea.android.ui.photos.Labels
import elea.android.ui.photos.OnScrim
import elea.android.ui.photos.Pill
import elea.android.ui.photos.Scrim
import elea.android.ui.photos.edit.CloseUp
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.drawPhoto
import elea.store.PhotoLabels
import kotlinx.coroutines.launch
import kotlin.math.abs

/** A photo of a comparison and all that its pane shows of it. */
internal class ComparedPhoto(
    val key: Long,
    /** Its place among all that are compared, which it keeps. */
    val number: Int,
    val origin: Origin,
    val ratio: Float,
    val version: Int,
    val takenAt: Long,
    val isFavourite: Boolean,
    /** Null where the server knows none. */
    val labels: PhotoLabels?,
    /** The preview or, until that is there, what stands in for it. */
    val image: Bitmap?,
    val preview: Bitmap?,
    /** There is no more than a small picture to compare, as without the server. */
    val isSmall: Boolean,
    /** There is not even that; a blur of its colours may stand in for it. */
    val isMissing: Boolean,
) {
    /** What the user can do with it depends on where it is. */
    enum class Origin { LIBRARY, PHONE, ALBUM }
}

/** Where a [photo] is on the screen. */
internal class Pane(
    val photo: ComparedPhoto,
    val at: Rect,
) {
    val frame = Frame(at.width, at.height, photo.ratio)
}

/** What the user does to the photos on the screen. */
internal interface StageActions {
    fun focus(key: Long)

    /** Null for the last photo, which stays. */
    val takeOut: ((Long) -> Unit)?

    /** Whether there are more photos so many screens on. */
    fun canTurn(by: Int): Boolean

    fun turn(by: Int)
}

/**
 * The [panes] on the screen, which show the same part of each photo, and those [beside] them by the side they are on. The
 * photo with the key [focused] is the one that something is done to; [detailOf] has what its pane shows of its file.
 */
@Composable
internal fun ComparisonStage(
    stage: StageState,
    panes: List<Pane>,
    beside: Map<Int, List<Pane>>,
    focused: Long?,
    labels: Labels,
    actions: StageActions,
    detailOf: @Composable (Pane) -> Detail,
) {
    val scope = rememberCoroutineScope()
    val latest by rememberUpdatedState(Touched(panes, actions))
    Box(
        Modifier
            .fillMaxSize()
            .clipToBounds()
            .pointerInput(stage) {
                detectMoves(stage, { latest }) { scope.launch { it() } }
            }.pointerInput(stage) {
                detectTapGestures(
                    onPress = { point -> latest.paneAt(point)?.let { latest.actions.focus(it.photo.key) } },
                    onDoubleTap = { point ->
                        latest.paneAt(point)?.let { scope.launch { stage.toggleZoom(it.frame, point - it.at.topLeft) } }
                    },
                )
            },
    ) {
        beside.forEach { (side, others) ->
            key(side) {
                Box(
                    Modifier
                        .fillMaxSize()
                        .graphicsLayer {
                            translationX = side * stage.width + stage.push
                            alpha = if (stage.push == 0f) 0f else 1f
                        }.clearAndSetSemantics {},
                ) { others.forEach { key(it.photo.key) { Picture(it, stage) } } }
            }
        }
        Box(Modifier.fillMaxSize().graphicsLayer { translationX = stage.push }) {
            panes.forEach { pane ->
                key(pane.photo.key) {
                    PaneOf(pane, stage, pane.photo.key == focused, labels, actions, detailOf(pane))
                }
            }
        }
    }
}

@Composable
private fun PaneOf(
    pane: Pane,
    stage: StageState,
    isFocused: Boolean,
    labels: Labels,
    actions: StageActions,
    detail: Detail,
) {
    val photo = pane.photo
    val scope = rememberCoroutineScope()
    val about = aboutOf(photo, labels)
    val focus = stringResource(R.string.tile_select)
    val zoom = stringResource(if (stage.zoom.isFit) R.string.comparison_zoom_in else R.string.comparison_zoom_out)
    val turns =
        listOf(1 to stringResource(R.string.comparison_next), -1 to stringResource(R.string.comparison_previous))
    val shape = MaterialTheme.shapes.medium
    val ring = if (isFocused) Modifier.border(2.dp, MaterialTheme.colorScheme.primary, shape) else Modifier
    Box(
        Modifier
            .at(pane)
            .clip(shape)
            .then(ring)
            .semantics {
                contentDescription = about
                role = Role.Image
                selected = isFocused
                onClick(focus) {
                    actions.focus(photo.key)
                    true
                }
                val zooms =
                    CustomAccessibilityAction(zoom) {
                        scope.launch { stage.toggleZoom(pane.frame, Offset(pane.at.width / 2, pane.at.height / 2)) }
                        true
                    }
                customActions =
                    turns.filter { (by) -> actions.canTurn(by) }.map { (by, name) ->
                        CustomAccessibilityAction(name) {
                            actions.turn(by)
                            true
                        }
                    } + zooms
            },
    ) {
        Picture(pane, stage) { detail.closeUp }
        Badge(photo, labels, Modifier.align(Alignment.TopStart).padding(8.dp))
        Pill(
            lackOf(photo),
            Modifier.align(Alignment.BottomCenter).padding(8.dp).clearAndSetSemantics {},
        )
        Box(Modifier.align(Alignment.TopEnd)) { TakeOut(actions.takeOut?.let { { it(photo.key) } }) }
    }
}

@Composable
private fun aboutOf(
    photo: ComparedPhoto,
    labels: Labels,
): String =
    listOfNotNull(
        stringResource(R.string.comparison_photo, labels.number(photo.number)),
        labels.moment(photo.takenAt),
        stringResource(R.string.tile_favourite).takeIf { photo.isFavourite },
        photo.labels?.stars?.let { labels.count(R.plurals.rating_stars, it) },
        stringResource(R.string.tile_only_on_phone).takeIf { photo.origin == ComparedPhoto.Origin.PHONE },
        lackOf(photo),
    ).joinToString()

/** What there is to say of a [photo] that cannot be judged by what shows of it. */
@Composable
private fun lackOf(photo: ComparedPhoto): String? =
    when {
        photo.isMissing -> stringResource(R.string.comparison_no_picture)
        photo.isSmall -> stringResource(R.string.comparison_small)
        else -> null
    }

private fun Modifier.at(pane: Pane): Modifier =
    layout { measurable, constraints ->
        val placeable = measurable.measure(Constraints.fixed(pane.at.width.toInt(), pane.at.height.toInt()))
        layout(constraints.maxWidth, constraints.maxHeight) {
            placeable.place(pane.at.left.toInt(), pane.at.top.toInt())
        }
    }

/** The photo in its [pane], and over its preview what is read of its file. */
@Composable
private fun Picture(
    pane: Pane,
    stage: StageState,
    closeUp: () -> CloseUp? = { null },
) {
    val place = { pane.frame.placeIn(stage.zoom) }
    Spacer(
        Modifier
            .fillMaxSize()
            .clipToBounds()
            .drawPhoto(place) { pane.photo.image }
            .drawCloseUp(place, closeUp),
    )
}

/** The number of a photo and how it is marked, which its description tells as well. */
@Composable
private fun Badge(
    photo: ComparedPhoto,
    labels: Labels,
    modifier: Modifier = Modifier,
) = CompositionLocalProvider(LocalContentColor provides OnScrim) {
    val style = MaterialTheme.typography.labelMedium.copy(fontWeight = FontWeight.SemiBold)
    Row(
        modifier
            .clearAndSetSemantics {}
            .background(Scrim, CircleShape)
            .height(24.dp)
            .padding(horizontal = 9.dp),
        Arrangement.spacedBy(5.dp),
        Alignment.CenterVertically,
    ) {
        Text(labels.number(photo.number), style = style)
        if (photo.isFavourite) EleaIcon(R.drawable.lucide_heart_filled, null, size = 12.dp)
        photo.labels?.stars?.let {
            Row(Modifier, Arrangement.spacedBy(2.dp), Alignment.CenterVertically) {
                Text(labels.number(it), style = style)
                EleaIcon(R.drawable.lucide_star_filled, null, size = 12.dp)
            }
        }
    }
}

/** Takes a photo out of the comparison; without an [action] it is the last one, which stays. */
@Composable
private fun TakeOut(action: (() -> Unit)?) {
    val name = stringResource(if (action == null) R.string.comparison_last else R.string.comparison_take_out)
    Named(name) {
        IconButton(
            { action?.invoke() },
            enabled = action != null,
            colors = IconButtonDefaults.iconButtonColors(contentColor = OnScrim, disabledContentColor = OnScrim),
        ) {
            Box(
                Modifier
                    .graphicsLayer { alpha = if (action == null) 0.4f else 1f }
                    .size(28.dp)
                    .background(Scrim, CircleShape),
                Alignment.Center,
            ) { EleaIcon(R.drawable.lucide_x, name, size = 18.dp) }
        }
    }
}

/** What fingers can touch at the moment. */
private class Touched(
    private val panes: List<Pane>,
    val actions: StageActions,
) {
    fun paneAt(point: Offset): Pane? = panes.firstOrNull { it.at.contains(point) }

    /** The one between two fingers may be the gap; then the zoom goes by the one next to it. */
    fun nearest(point: Offset): Pane? = panes.minByOrNull { (it.at.center - point).getDistanceSquared() }
}

private enum class Move {
    UNDECIDED,
    PINCH,
    PAN,

    /** To the side, which leads to the next photos. */
    TURN,

    /** Upwards or downwards, which does nothing and must not end as a tap. */
    NOTHING,
}

/** The share of the way the photos follow a finger to where there are no more. */
private const val RESISTANCE = 0.3f

private suspend fun PointerInputScope.detectMoves(
    stage: StageState,
    touched: () -> Touched,
    launch: (suspend () -> Unit) -> Unit,
) = awaitEachGesture {
    awaitFirstDown(requireUnconsumed = false)
    launch(stage::hold)
    var move = Move.UNDECIDED
    var pane: Pane? = null
    val speed = ThrowSpeed()
    var distance = Offset.Zero
    val begun = stage.push
    do {
        val event = awaitPointerEvent()
        val pan = event.calculatePan()
        val isPinched = event.changes.count { it.pressed && it.previousPressed } >= 2
        // Also when the first of two fingers is on a button, which a small photo has little room beside.
        if (isPinched && move != Move.PINCH && move != Move.TURN) {
            move = Move.PINCH
            // The one it began on goes on, whichever the fingers are over later.
            pane = null
        }
        distance += pan
        // The buttons on the photos come first.
        if (move == Move.UNDECIDED && event.changes.any { it.isConsumed }) move = Move.NOTHING
        if (move == Move.UNDECIDED && distance.getDistance() > viewConfiguration.touchSlop) {
            move =
                when {
                    !stage.zoom.isFit -> Move.PAN
                    abs(distance.x) > abs(distance.y) -> Move.TURN
                    else -> Move.NOTHING
                }
            distance = Offset.Zero
        }
        when (move) {
            Move.PINCH, Move.PAN -> {
                val centre = event.calculateCentroid(useCurrent = false)
                if (centre.isSpecified) {
                    val held = pane ?: touched().nearest(centre)
                    pane = held
                    if (held != null) stage.pinch(held.frame, centre - held.at.topLeft, pan, event.calculateZoom())
                }
            }

            Move.TURN -> {
                val way = begun + distance.x
                val isFree = touched().actions.canTurn(if (way < 0) 1 else -1)
                stage.pushTo(if (isFree) way else way * RESISTANCE)
            }

            Move.UNDECIDED, Move.NOTHING -> {}
        }
        if (move != Move.UNDECIDED) {
            speed.follow(event)
            event.changes.forEach { if (it.positionChanged()) it.consume() }
        }
    } while (event.changes.any { it.pressed })

    val velocity = speed.velocity(viewConfiguration.maximumFlingVelocity)
    val held = pane
    val by = if (move == Move.TURN) turnOf(stage.push, velocity.x, stage.width, density) else 0
    when {
        by != 0 && touched().actions.canTurn(by) -> touched().actions.turn(by)
        stage.push != 0f -> launch(stage::release)
        move == Move.PAN && held != null && !stage.zoom.isFit -> launch { stage.fling(held.frame, velocity, this) }
    }
}

/** How many screens on a finger leads that pushed the photos this far and left them with this [speed]. */
internal fun turnOf(
    push: Float,
    speed: Float,
    width: Float,
    density: Float,
): Int {
    val flick = 400 * density
    val by = if (push < 0) 1 else -1
    // Against the way, or as slowly, it takes them back.
    val isFlicked = abs(push) > 16 * density && speed * by < -flick
    val isFar = abs(push) > width / 3 && speed * by < flick
    return if (isFlicked || isFar) by else 0
}
