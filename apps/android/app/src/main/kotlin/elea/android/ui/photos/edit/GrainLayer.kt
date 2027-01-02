package elea.android.ui.photos.edit

import android.content.res.Resources
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.RenderEffect
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Canvas
import androidx.compose.ui.graphics.asComposeRenderEffect
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.CanvasDrawScope
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.LayoutDirection
import androidx.core.graphics.createBitmap
import elea.android.R
import elea.engine.Colour
import elea.engine.Grain
import elea.engine.PhotoDraft
import elea.engine.Rows
import elea.engine.Setting
import elea.engine.Space
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer
import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import androidx.compose.ui.graphics.RenderEffect as ComposeRenderEffect

internal val SHAPE_OF_GRAIN = listOf(Setting.GRAIN_SIZE, Setting.GRAIN_ROUGHNESS)

/** The most pixels of a pattern of grain, 32 MB: finer grain than that has no cells. */
private const val MOST_PIXELS = 8_000_000

/**
 * What grain is but for how strong it is, over what the crop leaves of a photo in so many pixels of the screen, and how
 * many [times] as many it is found for when that is enlarged.
 */
internal data class GrainShape(
    val size: Double,
    val roughness: Double,
    val width: Int,
    val height: Int,
    val times: Int = 1,
) {
    /** Whether [other] is the same in another size. */
    fun isLike(other: GrainShape): Boolean = size == other.size && roughness == other.roughness

    /** Takes a while. */
    fun find(): Grain {
        val grain =
            Colour.PLAIN
                .with(Setting.GRAIN, 100.0)
                .with(Setting.GRAIN_SIZE, size)
                .with(Setting.GRAIN_ROUGHNESS, roughness)
        return checkNotNull(Grain.of(grain.adjustments, width * times, height * times))
    }
}

/** Null without grain, and while the crop changes that it goes by. It is enlarged as [zoom] says. */
internal fun EditorState.grainShape(
    isCropping: Boolean,
    zoom: StageZoom,
): GrainShape? {
    if (isCropping || room.isEmpty || colour[Setting.GRAIN] == 0.0) return null
    val rest = Placement.of(draft.crop, room)
    val (width, height) = rest.pixelsOf(draft)
    val shape = GrainShape(colour[Setting.GRAIN_SIZE], colour[Setting.GRAIN_ROUGHNESS], width, height)
    // Only every doubling is found anew, not each pixel two fingers go.
    val enlarged = zoom.placementOf(this).scale / rest.scale * ROUNDED
    val times = generateSequence(1) { it * 2 }.takeWhile { it <= enlarged && it * it * width * height <= MOST_PIXELS }
    return shape.copy(times = times.lastOrNull() ?: 1)
}

/** How long the photo has to rest in its size before grain is found for that, in milliseconds. */
private const val RESTED = 120L

/** A pattern is stretched by at most as much as it is squeezed. */
private const val ROUNDED = 1.41f

private fun Placement.pixelsOf(draft: PhotoDraft): Pair<Int, Int> {
    val crop = rectOf(draft.crop)
    return max(crop.width.roundToInt(), 1) to max(crop.height.roundToInt(), 1)
}

/** Where on the stage grain for so many pixels lies; null while that shows none, or the photo moves. */
private fun EditorState.placeOfGrain(
    width: Int,
    height: Int,
    zoom: StageZoom,
): Rect? {
    if (showsPlain || swing != Swing() || room.isEmpty || colour[Setting.GRAIN] == 0.0) return null
    // It is not that of this crop, but for the rounding to whole pixels.
    val crop = draft.crop
    if (abs(width / crop.width - height / crop.height) * min(crop.width, crop.height) > 1) return null
    val shown = zoom.placementOf(this)
    val place = shown.rectOf(crop)
    if (shown.pixelsOf(draft) != width to height) return place
    val corner = Offset(place.left.roundToInt().toFloat(), place.top.roundToInt().toFloat())
    return Rect(corner, Size(width.toFloat(), height.toFloat()))
}

/**
 * The grain of an edit in an editor. How far it moves a pixel depends on what is there, so it cannot be laid over the
 * photo by itself as a [VignetteLayer].
 */
@Stable
internal interface GrainLayer {
    /** Has it ready for the shapes of [shape] until it is cancelled. */
    suspend fun follow(
        state: EditorState,
        shape: () -> GrainShape?,
    )

    /** Has the screen lay it over what the stage draws; null when there is nothing to lay. */
    fun effect(
        state: EditorState,
        zoom: StageZoom,
    ): ComposeRenderEffect? = null

    /** Draws the photo with it in place of all else the stage draws, or says that it does not. */
    fun DrawScope.drawGrained(
        state: EditorState,
        zoom: StageZoom,
    ): Boolean = false
}

/** For a stage that shows the photo in the [darkroom] and [zoom]. It stays while the photo [is cropped][isCropping]. */
@Composable
internal fun rememberGrain(
    state: EditorState,
    darkroom: Darkroom,
    zoom: StageZoom,
    isCropping: Boolean = false,
): GrainLayer {
    val resources = LocalResources.current
    val layer =
        remember(darkroom) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) ShaderGrain(resources) else PixelGrain(darkroom)
        }
    val crops by rememberUpdatedState(isCropping)
    LaunchedEffect(layer, state, zoom) { layer.follow(state) { state.grainShape(crops, zoom) } }
    return layer
}

/** Has the graphics chip lay it. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
private class ShaderGrain(
    resources: Resources,
) : GrainLayer {
    private var pattern: Pair<GrainShape, Bitmap>? by mutableStateOf(null)
    private val shader =
        RuntimeShader(resources.openRawResource(R.raw.grain).bufferedReader().use { it.readText() }).apply {
            val toLight = Space.SRGB.rgb.transform
            setFloatUniform("luminance", toLight[1], toLight[4], toLight[7])
        }

    override suspend fun follow(
        state: EditorState,
        shape: () -> GrainShape?,
    ) = withContext(Dispatchers.Default) {
        // The last one stays until the next is found, and for when there is grain again.
        snapshotFlow(shape).filterNotNull().collectLatest { wanted ->
            // While the photo glides or is zoomed, the last one is stretched.
            if (pattern?.first?.isLike(wanted) == true) delay(RESTED)
            pattern = wanted to wanted.find().use { it.texels().toBitmap() }
        }
    }

    override fun effect(
        state: EditorState,
        zoom: StageZoom,
    ): ComposeRenderEffect? {
        val (shape, pattern) = pattern ?: return null
        val place = state.placeOfGrain(shape.width, shape.height, zoom) ?: return null
        shader.setInputBuffer("pattern", BitmapShader(pattern, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP))
        shader.setFloatUniform("origin", place.left, place.top)
        shader.setFloatUniform("stretch", pattern.width / place.width, pattern.height / place.height)
        shader.setFloatUniform("size", pattern.width.toFloat(), pattern.height.toFloat())
        shader.setFloatUniform("amount", (state.colour[Setting.GRAIN] / 100).toFloat())
        return RenderEffect.createRuntimeShaderEffect(shader, "picture").asComposeRenderEffect()
    }
}

/** Has the processor lay it, for phones whose Android does not let an app do so on the graphics chip. */
private class PixelGrain(
    private val darkroom: Darkroom,
) : GrainLayer {
    /** All that is seen of an edit but the place on the screen. */
    private data class View(
        val photo: Shown,
        val draft: PhotoDraft,
        val colour: Colour,
        val shape: GrainShape,
    )

    private var painted: Pair<View, Bitmap>? by mutableStateOf(null)

    override suspend fun follow(
        state: EditorState,
        shape: () -> GrainShape?,
    ) = withContext(Dispatchers.Default) {
        GrainPainter().use { painter ->
            snapshotFlow {
                darkroom.shown?.let { shown -> shape()?.let { View(shown, state.draft, state.colour, it) } }
            }.filterNotNull()
                .conflate()
                .collect { painted = it to painter.paint(it.photo, it.draft, it.colour, it.shape) }
        }
    }

    override fun DrawScope.drawGrained(
        state: EditorState,
        zoom: StageZoom,
    ): Boolean {
        val (view, picture) = painted ?: return false
        val place = state.placeOfGrain(picture.width, picture.height, zoom)
        // Enlarged, the pixels of the picture would show and not the photo.
        if (place == null || place.width.roundToInt() != picture.width || view.draft != state.draft) return false
        drawImage(picture.asImageBitmap(), place.topLeft)
        return true
    }
}

/** Draws what the crop leaves of a photo with its vignette and grain, one after the other. */
private class GrainPainter : AutoCloseable {
    private var last: Pair<GrainShape, Grain>? = null
    private val vignette = VignetteLayer()

    // The screen may still show the last one and be about to show the one before.
    private var pictures = emptyList<Bitmap>()
    private var pixels = ByteArray(0)
    private var turn = 0

    fun paint(
        photo: Shown,
        draft: PhotoDraft,
        colour: Colour,
        shape: GrainShape,
    ): Bitmap {
        val picture = next(shape.width, shape.height)
        val size = Size(shape.width.toFloat(), shape.height.toFloat())
        val placement = Placement.of(draft.crop, Rect(Offset.Zero, size))
        CanvasDrawScope().draw(Density(1f), LayoutDirection.Ltr, Canvas(picture.asImageBitmap()), size) {
            drawEdit(draft, colour, placement, Swing(), photo, vignette)
        }
        picture.copyPixelsToBuffer(ByteBuffer.wrap(pixels))
        val rows = Rows(0, shape.height, shape.width, shape.height)
        grainOf(shape).draw(pixels, rows, colour[Setting.GRAIN])
        picture.copyPixelsFromBuffer(ByteBuffer.wrap(pixels))
        return picture
    }

    private fun next(
        width: Int,
        height: Int,
    ): Bitmap {
        if (pictures.firstOrNull()?.let { it.width == width && it.height == height } != true) {
            pictures = List(3) { createBitmap(width, height, hasAlpha = false) }
            pixels = ByteArray(pictures.first().byteCount)
        }
        turn = (turn + 1) % pictures.size
        return pictures[turn]
    }

    private fun grainOf(shape: GrainShape): Grain {
        last?.let { (of, grain) -> if (of == shape) return grain }
        close()
        return shape.find().also { last = shape to it }
    }

    override fun close() {
        last?.second?.close()
        last = null
    }
}
