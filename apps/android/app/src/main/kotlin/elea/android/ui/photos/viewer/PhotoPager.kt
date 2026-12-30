package elea.android.ui.photos.viewer

import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.RectF
import androidx.activity.compose.BackHandler
import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.PagerState
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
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
import androidx.compose.ui.unit.dp
import elea.android.ui.components.glassSource
import elea.store.Timeline
import kotlinx.coroutines.launch
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * Going back closes what [state] shows, which follows the finger of the gesture until then. The versions to look through
 * go first.
 */
@Composable
internal fun BackCloses(state: ViewerState) {
    val scope = rememberCoroutineScope()
    PredictiveBackHandler(enabled = !state.closing) { events ->
        try {
            events.collect { state.pullTo(Pull.of(it, state.room.width)) }
            scope.launch { state.close() }
        } catch (e: CancellationException) {
            scope.launch { state.release() }
            throw e
        }
    }
    BackHandler(state.versions && !state.closing, state::endVersions)
}

/** Tells [state] how much room there is. */
internal fun Modifier.measures(state: ViewerState): Modifier =
    layout { measurable, constraints ->
        val placeable = measurable.measure(constraints)
        state.room = Size(placeable.width.toFloat(), placeable.height.toFloat())
        layout(placeable.width, placeable.height) { placeable.place(0, 0) }
    }

/**
 * The photos and videos of [timeline], each filling the screen, to swipe between. The one shown comes out of its [tile]
 * and goes back into it; behind it glows what [glowOf] has of the page.
 */
@Composable
internal fun PhotoPager(
    state: ViewerState,
    timeline: Timeline,
    pager: PagerState,
    tile: () -> Rect?,
    glowOf: (Int) -> Bitmap?,
    modifier: Modifier = Modifier,
    page: @Composable (Int) -> Unit,
) {
    Box(Modifier.glassSource(depth = 1f)) {
        Ground(state, timeline, pager, glowOf)
        HorizontalPager(
            pager,
            Modifier.fillMaxSize().then(modifier).flies(state, tile),
            // Those next to it would only hold up the first frames of its way out of the tile.
            beyondViewportPageCount = if (state.isOpen) 1 else 0,
            pageSpacing = 32.dp,
            userScrollEnabled = state.turns,
            key = timeline::key,
        ) { page(it) }
    }
}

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
