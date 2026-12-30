package elea.android.ui.photos.edit

import android.content.ComponentCallbacks2
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.Matrix
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.exifinterface.media.ExifInterface
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import elea.android.ui.photos.decoding
import elea.core.PhotoSize
import elea.core.Place
import elea.core.Retouch
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import elea.engine.EyeSearch
import elea.engine.Part
import elea.store.Asset
import elea.store.Library
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.sqrt

/** By how much the pixels of a photo may be enlarged before that shows. */
internal const val ENLARGED = 1.1f

/** How many times as much of a photo is read as the screen shows, so that not every move has it read again. */
private const val AROUND = 2.25f

/** How long the fingers have to rest before it is read, and how long it stays for a photo that is whole again. */
internal const val FINGERS_REST = 120L
internal const val DETAIL_STAYS = 10_000L

/** An [area] of a photo, which goes from 0 to 1 across and down, by every so many of its pixels. */
internal data class Cut(
    val area: Rect,
    val every: Int,
) {
    /** Whether it has all that [other] would show. */
    fun serves(other: Cut): Boolean = every <= other.every && area.intersect(other.area) == other.area

    private fun pixels(size: PhotoSize) = area.width * size.width * area.height * size.height / every / every

    /** By so many fewer pixels of a photo of this [size] that there are at [most] as many. */
    fun within(
        most: Int,
        size: PhotoSize,
    ): Cut = generateSequence(this) { it.copy(every = it.every * 2) }.first { it.pixels(size) <= most }

    /** With as much around it as [most] pixels allow. */
    fun grown(
        most: Int,
        size: PhotoSize,
    ): Cut {
        val more = sqrt((most / pixels(size)).coerceIn(1f, AROUND))
        val (width, height) = (area.width * more).coerceAtMost(1f) to (area.height * more).coerceAtMost(1f)
        val left = (area.center.x - width / 2).coerceIn(0f, 1 - width)
        val top = (area.center.y - height / 2).coerceIn(0f, 1 - height)
        return copy(area = Rect(left, top, left + width, top + height))
    }
}

/** Whether a photo of this size enlarged [scale] times shows more than its preview has, which is so [wide]. */
internal fun PhotoSize.isBeyond(
    wide: Int,
    scale: Float,
): Boolean = scale * width > wide * ENLARGED && width > wide

/** What [zoom] has the screen show of the photo of [state]; null while its [preview], so many pixels wide, will do. */
internal fun cutOf(
    state: EditorState,
    zoom: StageZoom,
    preview: Int,
): Cut? {
    if (state.room.isEmpty) return null
    val placement = zoom.placementOf(state)
    val draft = state.draft
    val size = draft.size
    if (!size.isBeyond(preview, placement.scale)) return null
    val seen = placement.rectOf(draft.crop).intersect(state.room)
    if (seen.isEmpty) return null
    val source = draft.edit.source(size)
    val corners =
        listOf(seen.topLeft, seen.topRight, seen.bottomLeft, seen.bottomRight).map {
            val at = (it - placement.origin) / placement.scale
            val (x, y) = source.point(at.x.toDouble(), at.y.toDouble())
            Offset((x / size.width).toFloat().coerceIn(0f, 1f), (y / size.height).toFloat().coerceIn(0f, 1f))
        }
    val area = Rect(corners.minOf { it.x }, corners.minOf { it.y }, corners.maxOf { it.x }, corners.maxOf { it.y })
    return Cut(area, everyAt(placement.scale)).takeUnless { area.isEmpty }
}

/** By every how many of its pixels a photo that is shown [scale] times as large is read. */
internal fun everyAt(scale: Float): Int =
    generateSequence(1) { it * 2 }.takeWhile { it * scale <= ENLARGED }.lastOrNull() ?: 1

/**
 * Where the pixels of an image lie on a photo that goes from 0 to 1: its first [corner], and how far one pixel goes on
 * [across] and [down] the image.
 */
internal data class Lie(
    val corner: Offset,
    val across: Offset,
    val down: Offset,
) {
    /** To the pixels of a photo of this [size]. */
    fun matrix(size: PhotoSize) =
        Matrix().apply {
            setValues(floatArrayOf(across.x, down.x, corner.x, across.y, down.y, corner.y, 0f, 0f, 1f))
            postScale(size.width.toFloat(), size.height.toFloat())
        }

    companion object {
        /** That of a whole photo in so many pixels. */
        fun whole(
            width: Int,
            height: Int,
        ) = Lie(Offset.Zero, Offset(1f / width, 0f), Offset(0f, 1f / height))
    }
}

/** How a camera held a photo: its rows are columns if it [swaps], and it is then mirrored [across] and [down]. */
internal data class Posture(
    val swaps: Boolean,
    val across: Boolean,
    val down: Boolean,
) {
    /** Where the part [area] of the photo as it shows is in its file. */
    fun inFile(area: Rect): Rect {
        val (left, right) = if (across) 1 - area.right to 1 - area.left else area.left to area.right
        val (top, bottom) = if (down) 1 - area.bottom to 1 - area.top else area.top to area.bottom
        return if (swaps) Rect(top, left, bottom, right) else Rect(left, top, right, bottom)
    }

    /** The same for a [part] of a photo that shows [wide] by [high] pixels. */
    fun inFile(
        part: Part,
        wide: Int,
        high: Int,
    ): Part {
        val (left, right) = if (across) wide - part.right to wide - part.left else part.left to part.right
        val (top, bottom) = if (down) high - part.bottom to high - part.top else part.top to part.bottom
        return if (swaps) Part(top, left, bottom, right) else Part(left, top, right, bottom)
    }

    /** How the part [read] of a file of this [size] lies on the photo once it has so many [pixels]. */
    fun lie(
        read: IntRect,
        size: IntSize,
        pixels: IntSize,
    ): Lie {
        fun turned(
            x: Float,
            y: Float,
        ) = if (swaps) Offset(y, x) else Offset(x, y)

        fun mirrored(way: Offset) = Offset(if (across) -way.x else way.x, if (down) -way.y else way.y)
        val corner = turned(read.left.toFloat() / size.width, read.top.toFloat() / size.height)
        return Lie(
            mirrored(corner) + Offset(if (across) 1f else 0f, if (down) 1f else 0f),
            mirrored(turned(read.width.toFloat() / size.width / pixels.width, 0f)),
            mirrored(turned(0f, read.height.toFloat() / size.height / pixels.height)),
        )
    }

    /** Where the [retouch] of a photo that shows [wide] and [high] in parts of its longer side is in its file. */
    fun inFile(
        retouch: Retouch,
        wide: Double,
        high: Double,
    ): Retouch {
        fun turned(
            x: Double,
            y: Double,
        ) = if (swaps) Place(y, x) else Place(x, y)

        fun place(at: Place) = turned(if (across) wide - at.x else at.x, if (down) high - at.y else at.y)

        fun way(to: Place) = turned(if (across) -to.x else to.x, if (down) -to.y else to.y)

        fun pieces(spot: RetouchSpot) = spot.pieces.map { RetouchPiece(it.points.map(::place), way(it.from)) }
        return Retouch(
            retouch.spots.map { it.copy(pieces = pieces(it)) },
            retouch.eyes.map { it.copy(at = place(it.at)) },
        )
    }

    companion object {
        /** By the number of the Exif tag for it. */
        fun of(orientation: Int): Posture =
            when (orientation) {
                ExifInterface.ORIENTATION_FLIP_HORIZONTAL -> Posture(swaps = false, across = true, down = false)
                ExifInterface.ORIENTATION_ROTATE_180 -> Posture(swaps = false, across = true, down = true)
                ExifInterface.ORIENTATION_FLIP_VERTICAL -> Posture(swaps = false, across = false, down = true)
                ExifInterface.ORIENTATION_TRANSPOSE -> Posture(swaps = true, across = false, down = false)
                ExifInterface.ORIENTATION_ROTATE_90 -> Posture(swaps = true, across = true, down = false)
                ExifInterface.ORIENTATION_TRANSVERSE -> Posture(swaps = true, across = true, down = true)
                ExifInterface.ORIENTATION_ROTATE_270 -> Posture(swaps = true, across = false, down = true)
                else -> Posture(swaps = false, across = false, down = false)
            }
    }
}

/** Noise is told from the photo in squares of so many pixels, which have to lie as they do on the whole of it. */
internal const val GRID = 16

/** The pixels of a file of this [size] for the part [area] of it, in whole [squares][GRID] of [every] so many. */
internal fun pixelsOf(
    area: Rect,
    size: IntSize,
    every: Int = 1,
): IntRect {
    val step = every * GRID

    fun from(
        at: Float,
        length: Int,
    ) = (floor(at * length / step).toInt() * step).coerceIn(0, (length - 1) / step * step)

    fun to(
        at: Float,
        length: Int,
    ) = (ceil(at * length / step).toInt() * step).coerceIn(1, length)
    return IntRect(
        from(area.left, size.width),
        from(area.top, size.height),
        to(area.right, size.width),
        to(area.bottom, size.height),
    )
}

/** What a [cut] of a photo shows, whose pixels [lie] on it so. */
internal class CloseUp(
    val cut: Cut,
    val bitmap: Bitmap,
    val lie: Lie,
    /** Where it begins in the file, in its own pixels of [every] so many; null for a whole photo that stands upright. */
    val start: IntOffset? = null,
    val every: Int = 1,
) {
    val piece: Piece get() = Piece(bitmap, lie)
}

/**
 * Draws the spots and eyes of the edit on the [photo] and makes that sharper and quieter, and reads what the stage
 * shows of it in more pixels than its preview has, which it lets go of afterwards. The [magnifier] gets what it shows,
 * and red [eyes] are looked for in it. While a control [isHeld], the preview stays the same.
 */
@Composable
internal fun FollowPhoto(
    asset: Asset,
    library: Library,
    photo: Source.Ready,
    state: EditorState,
    zoom: StageZoom,
    magnifier: Magnifier? = null,
    eyes: EyeTool? = null,
    isHeld: () -> Boolean = { state.isMoving },
) {
    val context = LocalContext.current.applicationContext
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val negative = photo.negative
    DisposableEffect(context, photo) {
        val callbacks =
            OnLittleMemory {
                photo.negative.closeUp = null
                photo.refined?.closeUp = null
            }
        context.registerComponentCallbacks(callbacks)
        onDispose { context.unregisterComponentCallbacks(callbacks) }
    }
    LaunchedEffect(context, library, asset.key, photo, state) { photo.widen(context, library, asset, isHeld) }
    LaunchedEffect(asset.key, photo, negative, state, zoom, magnifier, eyes, lifecycle) {
        // Back from other apps, it is read again if the system wanted the memory meanwhile.
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            CloseUpFile(context, library, asset, negative.preview).use { file ->
                coroutineScope {
                    launch {
                        photo
                            .retouch(
                                snapshotFlow { state.shownRetouch },
                                file::retouched,
                            )
                    }
                    launch { photo.refine({ state.colour.refinement }, { magnifier?.isShown == true }) }
                    if (magnifier != null) launch { magnifier.follow(photo, file) }
                    if (eyes != null) launch { eyes.search(PhotoEyes(negative, file)) }
                    photo.enlarge(state, zoom, file)
                }
            }
        }
    }
}

/** Those of a photo without its edit. */
private class PhotoEyes(
    private val negative: Negative,
    private val file: CloseUpFile,
) : EyePictures {
    override val side = negative.preview.run { max(width, height) }

    override suspend fun inPreview(search: EyeSearch) =
        withContext(decoding) {
            val picture = negative.own
            val part = search.area(picture.width, picture.height)
            search.run(picture.pixels(part), part, picture.width, picture.height)
        }

    override suspend fun inFile(search: EyeSearch) = file.eyeAt(search)
}

private suspend fun Source.Ready.enlarge(
    state: EditorState,
    zoom: StageZoom,
    file: CloseUpFile,
) = snapshotFlow { cutOf(state, zoom, negative.preview.width)?.within(file.most, size) }.collectLatest { cut ->
    if (cut == null) {
        delay(DETAIL_STAYS)
        negative.closeUp = null
    } else if (negative.closeUp?.cut?.serves(cut) != true) {
        delay(FINGERS_REST)
        file.read(cut, size) { negative.closeUp = it }
    }
}

/** Lets go of what can be read again. */
internal class OnLittleMemory(
    private val act: () -> Unit,
) : ComponentCallbacks2 {
    override fun onTrimMemory(level: Int) = act()

    @Deprecated("Android calls the other one")
    override fun onLowMemory() = act()

    override fun onConfigurationChanged(configuration: Configuration) = Unit
}
