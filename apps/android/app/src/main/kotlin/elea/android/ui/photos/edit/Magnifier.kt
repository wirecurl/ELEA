package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.RoundRect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipPath
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.photos.decoding
import elea.android.ui.photos.viewer.isLate
import elea.android.ui.theme.EleaTheme
import elea.android.ui.theme.Motion
import elea.core.ApiException
import elea.core.Place
import elea.core.Retouch
import elea.engine.Colour
import elea.engine.Part
import elea.engine.PhotoDraft
import elea.engine.Refining
import elea.engine.Setting
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** How long it stays after the last change, so that it can be put elsewhere, in milliseconds. */
private const val LINGER = 3000L

/** How long what it has read stays for the next time. */
private const val KEEPS = 10_000L

/** So close to its own pixels, the photo shows by itself what the magnifier would. */
private const val NEAR = 0.9f

/** As if the screen were the frame that a crop is measured in. */
private val Actual = Placement(1f, Offset.Zero)

/**
 * Shows a part of the photo in its own pixels, beside where that is, while its noise and sharpness are being set. It is
 * for the eyes only: a screen reader does not hear of it.
 */
@Stable
internal class Magnifier(
    private val state: EditorState,
    private val zoom: StageZoom,
    private val space: MagnifierSpace,
) : StageTool {
    /** Whether there is anything to see in it yet. */
    enum class Sight {
        LOADING,
        READY,

        /** The file cannot be read. */
        FAILED,

        /** Only the server has it, which is out of reach. */
        OFFLINE,
    }

    /** Where it is, and what it shows. */
    data class View(
        /** On the stage. */
        val box: Rect,
        /** Of the frame that the crop is measured in, in pixels of the photo. */
        val seen: Rect,
        /** The same on the stage. */
        val around: Rect,
        /** What of the photo, which goes from 0 to 1 across and down, that takes. */
        val area: Rect,
    )

    /** What is being set, which it shows only for some of [REFINES]. */
    var setting: Setting? by mutableStateOf(null)
    private var isOpen by mutableStateOf(false)
    var sight by mutableStateOf(Sight.LOADING)
        private set

    /** What it shows without light and colour, with noise and sharpness as they are set and as they were. */
    var excerpt: Excerpt? by mutableStateOf(null)
        private set
    var untouched: Excerpt? by mutableStateOf(null)
        private set

    /** Where on the photo it was put, and where it is before. */
    private var place: Place? by mutableStateOf(null)
    private var start: Place? by mutableStateOf(null)
    private var taps by mutableIntStateOf(0)

    /** How far down the finger is that turns a dial over the photo; NaN without one. */
    private var finger by mutableFloatStateOf(Float.NaN)

    /** Null when the photo shows its own pixels, or when there is no room. */
    val view: View? by derivedStateOf(::find)
    val isShown: Boolean get() = isOpen && view != null

    override val takesAll: Boolean get() = false

    override fun strokeAt(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Stroke? = null

    /** Goes there. Two taps are still those that enlarge the photo. */
    override fun tap(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Boolean {
        if (setting in REFINES && at in map) {
            place = map.placeAt(at)
            finger = Float.NaN
            taps += 1
        }
        return false
    }

    /** A finger is [at] a point of the stage. */
    fun touch(at: Offset) {
        // It goes to the side, and what strays from that would only make the magnifier restless.
        if (state.isMoving && !(abs(at.y - finger) < space.finger / 2)) finger = at.y
    }

    private fun find(): View? {
        val stage = state.stage
        val placement = zoom.placementOf(state)
        if (state.room.isEmpty || placement.scale > NEAR) return null
        val draft = state.draft
        val crop = Actual.rectOf(draft.crop)
        val shows = seenOf(crop, placement)
        val frame = StageMap(draft, Actual)
        val spot = listOfNotNull(place, start).map(frame::pointOf).firstOrNull(shows::contains) ?: shows.center
        // As far from the edges of the crop as leaves it filled.
        val (across, down) = min(space.most, crop.width) / 2 to min(space.most, crop.height) / 2
        val middle =
            Offset(
                spot.x.coerceIn(crop.left + across, max(crop.right - across, crop.left + across)),
                spot.y.coerceIn(crop.top + down, max(crop.bottom - down, crop.top + down)),
            )
        val box =
            space.boxFor(
                middle * placement.scale + placement.origin,
                stage.size,
                placement.scale,
                finger.takeUnless { it.isNaN() },
            ) ?: return null
        val side = box.width.toInt().toFloat()
        val size = Size(min(side, crop.width), min(side, crop.height))
        // Whole pixels, or it would show none as it is.
        val corner = middle - Offset(size.width / 2, size.height / 2)
        val seen = Rect(Offset(corner.x.roundToInt().toFloat(), corner.y.roundToInt().toFloat()), size)
        return View(
            Rect(Offset(box.left.roundToInt().toFloat(), box.top.roundToInt().toFloat()), Size(side, side)),
            seen,
            Rect(seen.topLeft * placement.scale + placement.origin, size * placement.scale),
            draft.areaOf(seen),
        )
    }

    /** What the stage shows of a [crop], in the pixels of that. */
    private fun seenOf(
        crop: Rect,
        placement: Placement,
    ): Rect {
        val room = state.room
        val corner = (room.topLeft - placement.origin) / placement.scale
        return Rect(corner, room.size / placement.scale).intersect(crop)
    }

    /** Has it ready while it is needed, from the [file] of the [photo], until it is cancelled. */
    suspend fun follow(
        photo: Source.Ready,
        file: CloseUpFile,
    ) = coroutineScope {
        launch { findStart(photo) }
        launch { appear() }
        var ground: Ground? = null
        val wants = snapshotFlow { if (isOpen) view?.area?.let { Wanted(it, state.now.retouch) } else null }
        wants.collectLatest { wanted ->
            if (wanted == null) {
                delay(KEEPS)
                ground = null
                excerpt = null
                untouched = null
                return@collectLatest
            }
            val known = ground?.takeIf { it.retouch == wanted.retouch && it.serves(wanted.area) }
            if (known == null) sight = Sight.LOADING
            val excerpt = known?.excerpt ?: read(file, wanted) ?: return@collectLatest
            ground = Ground(excerpt, wanted.retouch)
            draw(excerpt, excerpt.partOf(wanted.area))
        }
    }

    private suspend fun read(
        file: CloseUpFile,
        wanted: Wanted,
    ): Excerpt? =
        try {
            file.pixels(wanted.area, wanted.retouch).also { if (it == null) sight = Sight.FAILED }
        } catch (e: ApiException) {
            sight = if (e is ApiException.Unreachable) Sight.OFFLINE else Sight.FAILED
            null
        }

    /** Draws the [part] of [ground] anew with each change of noise and sharpness. */
    private suspend fun draw(
        ground: Excerpt,
        part: Part,
    ) {
        untouched = ground
        snapshotFlow { state.colour.refinement }.conflate().collect { colour ->
            excerpt = if (colour == null) ground else withContext(decoding) { ground.refined(colour, part) } ?: ground
            sight = Sight.READY
        }
    }

    /** Looks for a place where noise and sharpness are to be seen, whenever the photo shows in another way. */
    private suspend fun findStart(photo: Source.Ready) {
        val picture by lazy { photo.image.toPixels() }
        snapshotFlow {
            if (setting !in REFINES || state.room.isEmpty) {
                null
            } else {
                state.draft to seenOf(Actual.rectOf(state.draft.crop), zoom.placementOf(state))
            }
        }.collectLatest { shown ->
            val (draft, seen) = shown ?: return@collectLatest
            val found =
                withContext(decoding) {
                    picture.contrastPlace(seen) { at -> draft.shareAt(at) }
                }
            val long = max(draft.size.width, draft.size.height).toDouble()
            start = Place(found.x * draft.size.width / long, found.y * draft.size.height / long)
        }
    }

    /** Shows it for a while whenever something changes that it is for. */
    private suspend fun appear() =
        snapshotFlow {
            if (setting in REFINES && start != null) {
                listOf(setting, state.colour.refinement, taps, state.isMoving, state.compares)
            } else {
                null
            }
        }.collectLatest { signs ->
            isOpen = signs != null
            if (signs == null || state.isMoving || state.compares) return@collectLatest
            delay(LINGER)
            isOpen = false
            finger = Float.NaN
        }

    private data class Wanted(
        val area: Rect,
        val retouch: Retouch,
    )

    /** What was read last. */
    private class Ground(
        val excerpt: Excerpt,
        val retouch: Retouch,
    ) {
        /** Whether it has all of an [area] with enough around it for noise and sharpness. */
        fun serves(area: Rect): Boolean {
            val size = excerpt.size
            val part = excerpt.partOf(area)
            val around =
                Part(
                    max(part.left - REACH, 0),
                    max(part.top - REACH, 0),
                    min(part.right + REACH, size.width),
                    min(part.bottom + REACH, size.height),
                )
            return around in excerpt.at
        }
    }
}

/** The part of the photo that has all of an [area] of it, which goes from 0 to 1 across and down. */
private fun Excerpt.partOf(area: Rect): Part =
    pixelsOf(area, IntSize(size.width, size.height)).run { Part(left, top, right, bottom) }

/** This [part] with noise and sharpness as in [colour]; null when that is nothing to be seen. */
private fun Excerpt.refined(
    colour: Colour,
    part: Part,
): Excerpt? = Refining.of(colour.adjustments, size.width, size.height, scale = 1.0)?.use { refined(it, part) }

/** The place of the photo, which goes from 0 to 1 across and down, that shows at a point of the frame. */
private fun PhotoDraft.shareAt(point: Offset): Offset {
    val (x, y) = edit.source(size).point(point.x.toDouble(), point.y.toDouble())
    return Offset((x / size.width).toFloat().coerceIn(0f, 1f), (y / size.height).toFloat().coerceIn(0f, 1f))
}

/** What of the photo shows in a part of the frame. */
private fun PhotoDraft.areaOf(seen: Rect): Rect {
    val corners = listOf(seen.topLeft, seen.topRight, seen.bottomLeft, seen.bottomRight).map(::shareAt)
    return Rect(corners.minOf { it.x }, corners.minOf { it.y }, corners.maxOf { it.x }, corners.maxOf { it.y })
}

@Composable
internal fun rememberMagnifier(
    state: EditorState,
    zoom: StageZoom,
): Magnifier {
    val density = LocalDensity.current
    return remember(state, zoom, density) { Magnifier(state, zoom, MagnifierSpace.of(density)) }
}

/** Tells the [magnifier] where a finger is, which it takes nothing from. */
internal fun Modifier.followedBy(magnifier: Magnifier): Modifier =
    pointerInput(magnifier) {
        awaitEachGesture {
            do {
                val event = awaitPointerEvent(PointerEventPass.Final)
                event.changes.firstOrNull { it.pressed }?.let { magnifier.touch(it.position) }
            } while (event.changes.any { it.pressed })
        }
    }

private val Corner = 12.dp

/** Shows the [magnifier] over the photo of a [PhotoStage], and frames what it shows there. */
@Composable
internal fun MagnifierLayer(
    state: EditorState,
    magnifier: Magnifier,
    darkroom: Darkroom,
    modifier: Modifier = Modifier,
) = Box(modifier.clearAndSetSemantics {}) {
    val view = magnifier.view
    AnimatedVisibility(
        magnifier.isShown,
        enter = fadeIn(Motion.control()),
        exit = fadeOut(Motion.control()),
    ) {
        // It stays where it was while it fades.
        val last = remember { arrayOfNulls<Magnifier.View>(1) }
        val shown = (view ?: last[0])?.also { last[0] = it } ?: return@AnimatedVisibility
        Glass(state, magnifier, darkroom, shown)
        Signs(state, magnifier, shown)
    }
}

@Composable
private fun Glass(
    state: EditorState,
    magnifier: Magnifier,
    darkroom: Darkroom,
    view: Magnifier.View,
) {
    val colours = EleaTheme.colors
    val pen = remember(colours) { Pen(colours.mark, colours.markEdge) }
    val ground = MaterialTheme.colorScheme.background
    val vignette = remember { VignetteLayer() }
    Canvas(Modifier.fillMaxSize()) {
        drawLine(outline(view.around, 2.dp.toPx()), isDashed = false, pen)
        val glass = outline(view.box, Corner.toPx())
        clipPath(glass) {
            drawRect(ground)
            // A photo that is smaller than it lies in its middle.
            val inside = view.box.size - view.seen.size
            val aside = Offset((inside.width / 2).toInt().toFloat(), (inside.height / 2).toInt().toFloat())
            val corner = view.box.topLeft + aside
            val near = Placement(1f, corner - view.seen.topLeft)
            val crop = near.rectOf(state.draft.crop).intersect(view.box)
            val isPlain = state.showsPlain
            val photo =
                if (isPlain) {
                    magnifier.untouched?.let { darkroom.plain?.closely(it) } ?: darkroom.plain
                } else {
                    darkroom.near ?: darkroom.shown
                }
            clipRect(crop.left, crop.top, crop.right, crop.bottom) {
                photo?.let {
                    state.run { drawEdit(draft, colour, near, Swing(), it, vignette.takeUnless { isPlain }) }
                }
            }
        }
        drawLine(glass, isDashed = false, pen)
    }
}

private operator fun Size.minus(other: Size) = Size(width - other.width, height - other.height)

private fun DrawScope.outline(
    rect: Rect,
    radius: Float,
) = Path().apply { addRoundRect(RoundRect(rect, CornerRadius(radius))) }

/** What there is to say in the magnifier. */
@Composable
private fun Signs(
    state: EditorState,
    magnifier: Magnifier,
    view: Magnifier.View,
) {
    val side = with(LocalDensity.current) { view.box.width.toDp() }
    val place = Modifier.offset { IntOffset(view.box.left.roundToInt(), view.box.top.roundToInt()) }.size(side)
    Box(place) {
        val sight = magnifier.sight
        val waits = isLate(sight == Magnifier.Sight.LOADING)
        when {
            waits -> CircularProgressIndicator(Modifier.align(Alignment.Center))
            sight == Magnifier.Sight.FAILED -> Problem(R.string.edit_magnifier_failed)
            sight == Magnifier.Sight.OFFLINE -> Problem(R.string.edit_magnifier_offline)
        }
        if (state.showsPlain && sight == Magnifier.Sight.READY) {
            Text(
                stringResource(R.string.edit_magnifier_before),
                Modifier
                    .align(Alignment.BottomStart)
                    .padding(8.dp)
                    .background(MaterialTheme.colorScheme.surfaceContainer.copy(alpha = 0.94f), CircleShape)
                    .padding(horizontal = 10.dp, vertical = 4.dp),
                color = MaterialTheme.colorScheme.onSurface,
                style = MaterialTheme.typography.labelMedium,
            )
        }
    }
}

@Composable
private fun Problem(
    @StringRes text: Int,
) = Column(
    Modifier
        .fillMaxSize()
        .background(MaterialTheme.colorScheme.surfaceContainer.copy(alpha = 0.94f), RoundedCornerShape(Corner))
        .padding(12.dp),
    Arrangement.Center,
    Alignment.CenterHorizontally,
) {
    Text(
        stringResource(text),
        color = MaterialTheme.colorScheme.onSurface,
        textAlign = TextAlign.Center,
        style = MaterialTheme.typography.bodySmall,
    )
}
