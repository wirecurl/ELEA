package elea.android.ui.photos.viewer

import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.RectF
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.unit.dp
import elea.android.ui.components.ThrowSpeed
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min

private val smooth = Paint(Paint.FILTER_BITMAP_FLAG)

/** Draws what [image] gives at [place]; both are read while drawing, so that zooming needs no new layout. */
internal fun Modifier.drawPhoto(
    place: () -> Rect,
    image: () -> Bitmap?,
): Modifier =
    drawBehind {
        val bitmap = image() ?: return@drawBehind
        val rect = place().holding(bitmap.width, bitmap.height)
        val target = RectF(rect.left, rect.top, rect.right, rect.bottom)
        drawIntoCanvas { it.nativeCanvas.drawBitmap(bitmap, null, target, smooth) }
    }

/**
 * As much of this place as a picture of so many pixels fills without being distorted. Until the picture of a new edit is
 * there the one before may be of another shape. The tiny ones that stand in are never quite of the photo's shape.
 */
internal fun Rect.holding(
    pixelsWide: Int,
    pixelsHigh: Int,
): Rect {
    val stretch = pixelsWide / pixelsHigh.toFloat() * height / width
    if (max(pixelsWide, pixelsHigh) < SMALLEST || abs(stretch - 1) < OTHER_SHAPE) return this
    val size = Size(width * min(stretch, 1f), height / max(stretch, 1f))
    return Rect(center - Offset(size.width / 2, size.height / 2), size)
}

private const val SMALLEST = 100
private const val OTHER_SHAPE = 0.05f

/**
 * What fingers do to the photo shown: a tap, a double tap, pinching, moving it about, pulling it down and, if it is
 * [holdable], holding it. Nothing of that begins while it [isTurning] to another photo. The [text] on it comes first.
 */
internal fun Modifier.photoGestures(
    state: ViewerState,
    scope: CoroutineScope,
    zooms: Boolean,
    holdable: Holdable?,
    haptics: HapticFeedback,
    text: () -> TextTouch? = { null },
    isTurning: () -> Boolean,
): Modifier =
    pointerInput(state, zooms) { detectMoves(state, scope, zooms, isTurning) }
        .pointerInput(state, zooms, holdable) {
            detectTapGestures(
                onPress = {
                    tryAwaitRelease()
                    holdable?.letGo()
                },
                onLongPress =
                    holdable?.let { photo ->
                        { point ->
                            val isOnText = text()?.isOnWord(point) == true
                            if (state.isOpen && !state.closing && !isTurning() && !isOnText) {
                                haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                                photo.hold()
                            }
                        }
                    },
                onTap = { point -> if (text()?.tap(point) != true) state.controls = !state.controls },
                onDoubleTap =
                    if (zooms) {
                        { point -> if (state.isOpen && !state.closing) scope.launch { state.toggleZoom(point) } }
                    } else {
                        null
                    },
            )
        }

/** What fingers do to the text on a photo. */
internal interface TextTouch {
    /** Whether a finger at [point] would select. */
    fun isOnWord(point: Offset): Boolean

    /** Takes a tap at [point], and says whether that meant the text. */
    fun tap(point: Offset): Boolean
}

/** Something that is so for as long as a finger holds the photo. */
internal interface Holdable {
    fun hold()

    /** A finger left the photo; one that did not hold it ends nothing. */
    fun letGo()
}

private enum class Move {
    UNDECIDED,
    PINCH,
    PAN,
    PULL,

    /** Upwards, which does nothing and must not end as a tap. */
    UP,

    /** To the side, which turns to the next photo. */
    NOT_OURS,
}

private suspend fun PointerInputScope.detectMoves(
    state: ViewerState,
    scope: CoroutineScope,
    zooms: Boolean,
    isTurning: () -> Boolean,
) = awaitEachGesture {
    awaitFirstDown(requireUnconsumed = false)
    if (!state.isOpen || state.closing) return@awaitEachGesture
    scope.launch { state.hold() }
    var move = if (isTurning()) Move.NOT_OURS else Move.UNDECIDED
    val speed = ThrowSpeed()
    var distance = Offset.Zero
    do {
        val event = awaitPointerEvent()
        val pan = event.calculatePan()
        val pinched = zooms && event.changes.count { it.pressed && it.previousPressed } >= 2
        if (pinched && (move == Move.UNDECIDED || move == Move.PAN)) move = Move.PINCH
        distance += pan
        // A finger that holds a photo for its motion moves nothing any more.
        if (move == Move.UNDECIDED && event.changes.any { it.isConsumed }) move = Move.NOT_OURS
        if (move == Move.UNDECIDED && distance.getDistance() > viewConfiguration.touchSlop) {
            move =
                when {
                    !state.zoom.isFit -> Move.PAN
                    distance.y > abs(distance.x) -> Move.PULL
                    -distance.y > abs(distance.x) -> Move.UP
                    else -> Move.NOT_OURS
                }
            // The photo begins to move from where it is, not with a jump.
            distance = Offset.Zero
        }
        when (move) {
            Move.PINCH, Move.PAN -> {
                val centre = event.calculateCentroid(useCurrent = false)
                if (centre.isSpecified) state.pinch(centre, pan, event.calculateZoom())
            }

            Move.PULL -> {
                state.pullTo(Pull.of(distance, size.height.toFloat()))
            }

            Move.UNDECIDED, Move.UP, Move.NOT_OURS -> {}
        }
        if (move != Move.UNDECIDED && move != Move.NOT_OURS) {
            speed.follow(event)
            event.changes.forEach { if (it.positionChanged()) it.consume() }
        }
    } while (event.changes.any { it.pressed })

    val velocity = speed.velocity(viewConfiguration.maximumFlingVelocity)
    if (move == Move.PAN && !state.zoom.isFit) {
        scope.launch { state.fling(velocity, this@detectMoves) }
    }
    if (move == Move.PULL && closes(distance.y, velocity.y, size.height.toFloat(), 1.dp.toPx())) {
        scope.launch { state.close() }
    } else if (state.pull != Pull()) {
        scope.launch { state.release() }
    }
}
