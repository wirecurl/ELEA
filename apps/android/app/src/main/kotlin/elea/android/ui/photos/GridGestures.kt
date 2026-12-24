package elea.android.ui.photos

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.hapticfeedback.HapticFeedback
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.AwaitPointerEventScope
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerEventTimeoutCancellationException
import androidx.compose.ui.input.pointer.PointerId
import androidx.compose.ui.input.pointer.PointerInputChange
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Job
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch

/**
 * Changes the level with two fingers. Sees events before the scrolling below it does, which stops as soon as a second
 * finger is down.
 */
internal suspend fun PointerInputScope.detectPinch(
    scope: CoroutineScope,
    state: GridState,
) {
    var settling: Job? = null
    awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        var pinching = false
        do {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            if (event.changes.count { it.pressed && it.previousPressed } >= 2) {
                if (!pinching) settling?.cancel()
                pinching = true
                val centre = event.calculateCentroid(useCurrent = false)
                if (centre.isSpecified) state.pinch(centre, event.calculatePan().y, event.calculateZoom())
            }
            // The finger that stays longer than the other must not scroll or tap.
            if (pinching) event.changes.forEach { it.consume() }
        } while (event.changes.any { it.pressed })
        if (pinching) settling = scope.launch { state.settle() }
    }
}

/** What fingers do to the tiles of a grid. */
internal class TileGestures(
    private val scope: CoroutineScope,
    private val state: GridState,
    private val selection: Selection,
    private val haptics: HapticFeedback,
    private val onOpen: (Long) -> Unit,
    private val onMenu: (MenuAt) -> Unit,
) {
    /**
     * Tapping opens a photo, or picks it once some are; a long press picks, and goes on to those it is dragged over. The
     * first one picked, without going on, also asks for its menu.
     */
    suspend fun PointerInputScope.detect() {
        awaitEachGesture {
            // Consumed when it stops the grid from scrolling on.
            val down = awaitFirstDown()
            val up =
                try {
                    withTimeout(viewConfiguration.longPressTimeoutMillis) { awaitUpInPlace(down) }
                } catch (_: PointerEventTimeoutCancellationException) {
                    longPress(down.id, down.position)
                    return@awaitEachGesture
                }
            if (up != null) {
                up.consume()
                tap(up.position)
            }
        }
    }

    /**
     * The end of a tap; null when the finger slid or something else took it. The grid takes only what goes up or down,
     * so a slide to the side has to end here.
     */
    private suspend fun AwaitPointerEventScope.awaitUpInPlace(down: PointerInputChange): PointerInputChange? {
        while (true) {
            val change = awaitPointerEvent().changes.firstOrNull { it.id == down.id } ?: return null
            val slid = (change.position - down.position).getDistance() > viewConfiguration.touchSlop
            if (slid || change.isConsumed) return null
            if (change.changedToUp()) return change
            // The scrolling around the grid takes a move only after the grid has seen it.
            if (awaitPointerEvent(PointerEventPass.Final).changes.any { it.isConsumed }) return null
        }
    }

    private fun tap(point: Offset) {
        val timeline = state.timeline ?: return
        val index = state.tileAt(point)
        when {
            index != null && selection.isEmpty -> {
                onOpen(timeline.key(index))
            }

            index != null -> {
                selection.toggle(timeline.key(index))
            }

            !selection.isEmpty -> {
                val month = state.headingAt(point)?.let(timeline.months::get) ?: return
                selection.toggle(timeline, month.first until month.first + month.count)
            }
        }
    }

    private suspend fun AwaitPointerEventScope.longPress(
        pointer: PointerId,
        start: Offset,
    ) {
        val timeline = state.timeline ?: return
        val index = state.tileAt(start) ?: return
        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        var isAlone = selection.isEmpty
        var lifted = false
        selection.beginSweep(timeline, index)
        val edge = EDGE.toPx()
        var point = start
        var scrolling: Job? = null
        try {
            while (true) {
                val change = awaitPointerEvent().changes.firstOrNull { it.id == pointer } ?: break
                if (change.isConsumed) break
                change.consume()
                if (!change.pressed) {
                    lifted = true
                    break
                }
                // A finger that only holds a photo near the top or bottom must not scroll the grid away under it.
                val moved = (change.position - start).getDistance() > viewConfiguration.touchSlop
                if (scrolling == null && !moved) continue
                point = change.position
                scrolling = scrolling ?: scope.launch { scrollAtEdges(edge) { point } }
                sweepTo(point)
                if (selection.keys.size != 1) isAlone = false
            }
        } finally {
            scrolling?.cancel()
            selection.endSweep()
        }
        val key = selection.keys.singleOrNull()
        if (lifted && isAlone && key != null) onMenu(MenuAt(key, start))
    }

    private fun sweepTo(point: Offset) {
        val timeline = state.timeline ?: return
        val index = state.tileNear(point) ?: return
        if (selection.sweepTo(timeline, index)) haptics.performHapticFeedback(HapticFeedbackType.SegmentFrequentTick)
    }

    /** Scrolls on while the finger is near the top or bottom of the grid, faster the nearer it is. */
    private suspend fun CoroutineScope.scrollAtEdges(
        edge: Float,
        point: () -> Offset,
    ) {
        var last = withFrameNanos { it }
        while (isActive) {
            val now = withFrameNanos { it }
            val viewport = state.viewport
            val y = point().y
            val above = state.covered + edge - y
            val below = y - (viewport.height - viewport.bottom - edge)
            val depth =
                when {
                    above > 0 -> -above
                    below > 0 -> below
                    else -> 0f
                } / edge
            if (depth != 0f) {
                state.scrollBy(depth.coerceIn(-1.5f, 1.5f) * SPEED * viewport.height * (now - last) / 1e9f)
                sweepTo(point())
            }
            last = now
        }
    }

    private companion object {
        val EDGE = 72.dp

        /** Screens per second at the edge. */
        const val SPEED = 1.2f
    }
}
