package elea.android.ui.photos.edit

import android.app.ActivityManager
import android.content.ComponentCallbacks2
import android.content.Context
import android.content.res.Configuration
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BitmapRegionDecoder
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.os.Build
import android.os.ParcelFileDescriptor
import androidx.annotation.RequiresApi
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
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.decodeWithin
import elea.android.ui.photos.decoding
import elea.android.ui.photos.unlessUnreadable
import elea.core.ApiException
import elea.core.PhotoSize
import elea.core.Place
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import elea.engine.Part
import elea.engine.Retouching
import elea.store.Asset
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlin.math.abs
import kotlin.math.ceil
import kotlin.math.floor
import kotlin.math.max
import kotlin.math.min
import kotlin.math.sqrt
import android.graphics.Rect as AndroidRect

/** By how much the pixels of a photo may be enlarged before that shows. */
internal const val ENLARGED = 1.1f

/** How many times as much of a photo is read as the screen shows, so that not every move has it read again. */
private const val AROUND = 2.25f

/**
 * What part of the memory of a phone a close-up may take, and the most pixels of one: 32 MB, for a moment three times
 * that, as it is read into the memory of the app and the one before it still shows, and four times as much with spots.
 */
private const val SHARE = 256
private const val MOST_PIXELS = 8_000_000L

/** Of a pixel. */
private const val BYTES = 4

/** How long the fingers have to rest before it is read, and how long it stays for a photo that is whole again. */
private const val RESTED = 120L
private const val KEPT = 10_000L

/** From here on a close-up has no more to show than the preview. */
private const val COARSEST = 16

/** How the shape of a file may differ from that of its preview, which has been rounded to whole pixels. */
private const val CROOKED = 0.02f

private val Whole = Rect(0f, 0f, 1f, 1f)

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
    val every = generateSequence(1) { it * 2 }.takeWhile { it * placement.scale <= ENLARGED }.lastOrNull() ?: 1
    return Cut(area, every).takeUnless { area.isEmpty }
}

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

    /** Where the [spot] of a photo that shows [wide] and [high] in parts of its longer side is in its file. */
    fun inFile(
        spot: RetouchSpot,
        wide: Double,
        high: Double,
    ): RetouchSpot {
        fun turned(
            x: Double,
            y: Double,
        ) = if (swaps) Place(y, x) else Place(x, y)

        fun place(at: Place) = turned(if (across) wide - at.x else at.x, if (down) high - at.y else at.y)

        fun way(to: Place) = turned(if (across) -to.x else to.x, if (down) -to.y else to.y)
        return spot.copy(pieces = spot.pieces.map { RetouchPiece(it.points.map(::place), way(it.from)) })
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
)

/**
 * Draws the spots of the edit on the [photo] and makes that sharper and quieter, and reads what the stage shows of it in
 * more pixels than its preview has, which it lets go of afterwards.
 */
@Composable
internal fun FollowPhoto(
    asset: Asset,
    library: Library,
    photo: Source.Ready,
    state: EditorState,
    zoom: StageZoom,
) {
    val context = LocalContext.current.applicationContext
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val negative = photo.negative
    DisposableEffect(context, photo) {
        val callbacks =
            OnLittleMemory {
                negative.closeUp = null
                photo.refined?.closeUp = null
            }
        context.registerComponentCallbacks(callbacks)
        onDispose { context.unregisterComponentCallbacks(callbacks) }
    }
    LaunchedEffect(asset.key, photo, state, zoom, lifecycle) {
        // Back from other apps, it is read again if the system wanted the memory meanwhile.
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            CloseUpFile(context, library, asset, negative.preview).use { file ->
                coroutineScope {
                    launch {
                        photo
                            .retouch(
                                snapshotFlow { if (state.isSpotless) emptyList() else state.now.spots },
                                file::retouched,
                            )
                    }
                    launch { photo.refine { state.colour.refinement } }
                    if (!asset.file.isRaw) photo.enlarge(state, zoom, file)
                }
            }
        }
    }
}

private suspend fun Source.Ready.enlarge(
    state: EditorState,
    zoom: StageZoom,
    file: CloseUpFile,
) = snapshotFlow { cutOf(state, zoom, negative.preview.width)?.within(file.most, size) }.collectLatest { cut ->
    if (cut == null) {
        delay(KEPT)
        negative.closeUp = null
    } else if (negative.closeUp?.cut?.serves(cut) != true) {
        delay(RESTED)
        file.read(cut, size) { negative.closeUp = it }
    }
}

private class OnLittleMemory(
    private val act: () -> Unit,
) : ComponentCallbacks2 {
    override fun onTrimMemory(level: Int) = act()

    @Deprecated("Android calls the other one")
    override fun onLowMemory() = act()

    override fun onConfigurationChanged(configuration: Configuration) = Unit
}

/** The file of an [asset] without its edit, on the phone or from the server, in the colours of its [preview]. */
private class CloseUpFile(
    private val context: Context,
    private val library: Library,
    private val asset: Asset,
    private val preview: Bitmap,
) : AutoCloseable {
    private val space = preview.colorSpace.toDraw()
    private val phone = PhoneImages(context, library.phone)

    /** The most pixels to have in the memory. */
    val most =
        ActivityManager
            .MemoryInfo()
            .also { context.getSystemService(ActivityManager::class.java).getMemoryInfo(it) }
            .run { minOf(totalMem / SHARE / BYTES, MOST_PIXELS) }
            .toInt()
    private var parts: Parts? = null
    private var isWhole = Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU

    /** Gives [onRead] what [cut] shows of a photo of this [size] and some more, unless the file cannot be had. */
    suspend fun read(
        cut: Cut,
        size: PhotoSize,
        onRead: (CloseUp) -> Unit,
    ) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && !isWhole) {
            val parts = parts ?: open().also { parts = it }
            val read = withContext(decoding) { parts?.read(cut.grown(most, size), space)?.also(onRead) }
            if (read != null) return
        }
        whole()?.let { onRead(CloseUp(Cut(Whole, every = 1), it, Lie.whole(it.width, it.height))) }
    }

    /** What this has read with [spots] on it, going on from the [last] one; null when it cannot be read what they show. */
    suspend fun retouched(
        closeUp: CloseUp,
        spots: List<RetouchSpot>,
        last: RetouchedCloseUp?,
    ): RetouchedCloseUp? {
        if (closeUp.start == null) return withContext(decoding) { closeUp.retouched(spots, last) }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return null
        val parts = parts ?: open().also { parts = it }
        return withContext(decoding) { parts?.retouched(closeUp, closeUp.start, spots, last, space) }
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private suspend fun open(): Parts? {
        val own = phone.uneditedFile(asset.key)
        val file = own ?: original()?.let { ParcelFileDescriptor.open(it, ParcelFileDescriptor.MODE_READ_ONLY) }
        val parts = file?.use { withContext(decoding) { Parts.of(it, preview) } }
        // What Android does not read in parts it may read as a whole.
        isWhole = file != null && parts == null
        return parts
    }

    private suspend fun whole(): Bitmap? {
        phone.unedited(asset.key, most * BYTES, space)?.let { return it }
        val type = asset.file.mimeType
        if (type == null || !ImageDecoder.isMimeTypeSupported(type)) return null
        return original()?.let { decodeWithin(ImageDecoder.createSource(it), most * BYTES, space) }
    }

    private suspend fun original() =
        try {
            library.unedited(asset.key, Rendition.ORIGINAL)
        } catch (_: ApiException) {
            // Without the server it is tried again with the next move.
            null
        }

    override fun close() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) parts?.close()
    }
}

/** A file of which Android reads any part by itself. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
private class Parts(
    private val decoder: BitmapRegionDecoder,
    private val posture: Posture,
) : AutoCloseable {
    /** By fewer pixels than [cut] has if there is no memory for those; null if it cannot be read. */
    fun read(
        cut: Cut,
        space: ColorSpace,
        every: Int = cut.every,
    ): CloseUp? {
        val file = IntSize(decoder.width, decoder.height)
        val pixels = pixelsOf(posture.inFile(cut.area), file, every)
        val options =
            BitmapFactory.Options().apply {
                inSampleSize = every
                inPreferredColorSpace = space
                // Only the graphics chip needs it.
                inPreferredConfig = Bitmap.Config.HARDWARE
            }
        val bitmap =
            try {
                decoder.decodeRegion(pixels.run { AndroidRect(left, top, right, bottom) }, options)
            } catch (_: OutOfMemoryError) {
                return if (every < COARSEST) read(cut, space, every * 2) else null
            } ?: return null
        val lie = posture.lie(pixels, file, IntSize(bitmap.width, bitmap.height))
        return CloseUp(cut, bitmap, lie, IntOffset(pixels.left / every, pixels.top / every), every)
    }

    /** A [closeUp] that begins at [start] of this file with [spots] on it, which lie on the photo as it shows. */
    fun retouched(
        closeUp: CloseUp,
        start: IntOffset,
        spots: List<RetouchSpot>,
        last: RetouchedCloseUp?,
        space: ColorSpace,
    ): RetouchedCloseUp? {
        val every = closeUp.every
        // As if all of the file had been read by every so many pixels.
        val (width, height) = max(decoder.width / every, 1) to max(decoder.height / every, 1)
        val right = min(start.x + closeUp.bitmap.width, width)
        val bottom = min(start.y + closeUp.bitmap.height, height)
        val long = max(decoder.width, decoder.height).toDouble()
        val sides = Place(decoder.width / long, decoder.height / long)
        val (wide, high) = if (posture.swaps) Place(sides.y, sides.x) else sides
        val at = Part(start.x, start.y, right, bottom)

        fun own(spots: List<RetouchSpot>) = spots.map { posture.inFile(it, wide, high) }
        val begin = { before: List<RetouchSpot>? -> Retouching.of(own(spots), width, height, at, before?.let(::own)) }
        return closeUp.retouched(spots, last, at, begin) { read(it, every, space) }
    }

    private fun read(
        part: Part,
        every: Int,
        space: ColorSpace,
    ): Bitmap? {
        val options =
            BitmapFactory.Options().apply {
                inSampleSize = every
                inPreferredColorSpace = space
            }
        val area = part.run { AndroidRect(left * every, top * every, right * every, bottom * every) }
        val bitmap = decoder.decodeRegion(area, options)
        return bitmap?.takeIf { it.width >= part.width && it.height >= part.height }
    }

    override fun close() = decoder.recycle()

    companion object {
        /** Null if Android cannot read parts of [file], or if it is not of the shape of its [preview]. */
        fun of(
            file: ParcelFileDescriptor,
            preview: Bitmap,
        ): Parts? =
            unlessUnreadable {
                val exif = ExifInterface(file.fileDescriptor)
                val orientation =
                    exif.getAttributeInt(ExifInterface.TAG_ORIENTATION, ExifInterface.ORIENTATION_UNDEFINED)
                val posture = Posture.of(orientation)
                val decoder = BitmapRegionDecoder.newInstance(file)
                val (width, height) =
                    if (posture.swaps) decoder.height to decoder.width else decoder.width to decoder.height
                val shape = width.toFloat() / height * preview.height / preview.width
                if (abs(shape - 1) < CROOKED) Parts(decoder, posture) else null.also { decoder.recycle() }
            }
    }
}
