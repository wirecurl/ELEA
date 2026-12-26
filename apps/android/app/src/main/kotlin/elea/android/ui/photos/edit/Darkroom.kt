package elea.android.ui.photos.edit

import android.content.res.Resources
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RectF
import android.os.Build
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.core.graphics.createBitmap
import androidx.core.graphics.scale
import elea.core.PhotoSize
import elea.engine.Colour
import elea.engine.Development
import elea.engine.Fineness
import elea.engine.LookTable
import elea.engine.Rows
import elea.engine.Setting
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.nio.ByteBuffer
import kotlin.coroutines.CoroutineContext
import kotlin.math.roundToInt
import kotlin.math.sqrt

/** How long light and colour stay as they are before they are drawn as the server does, in milliseconds. */
private const val SETTLED = 150L

/** As many pixels as an older phone draws while a finger moves. */
private const val QUICK_PIXELS = 1_000_000f

internal val smooth = Paint(Paint.FILTER_BITMAP_FLAG or Paint.ANTI_ALIAS_FLAG)

/** A photo the way the screen shows it. */
internal fun interface Shown {
    /** Draws it with [matrix], which leads from a photo of this [size] to the canvas and enlarges it [scale] times. */
    fun drawOn(
        canvas: Canvas,
        matrix: Matrix,
        size: PhotoSize,
        scale: Float,
    )
}

/** Has the [matrix] of a photo of this [size] begin at the pixels of an image that lies on it so. */
internal fun Lie.placed(
    matrix: Matrix,
    size: PhotoSize,
) = Matrix(matrix).also { it.preConcat(matrix(size)) }

internal class Picture(
    private val bitmap: Bitmap,
) : Shown {
    override fun drawOn(
        canvas: Canvas,
        matrix: Matrix,
        size: PhotoSize,
        scale: Float,
    ) = synchronized(bitmap) {
        canvas.drawBitmap(bitmap, Lie.whole(bitmap.width, bitmap.height).placed(matrix, size), smooth)
    }
}

/** An image and how it [lies][lie] on the photo that it is, or that it is a part of. */
internal class Piece(
    val bitmap: Bitmap,
    val lie: Lie,
)

/** The photo as its file is: a [preview] of it and, once that is enlarged, a [closeUp] of what the screen shows. */
@Stable
internal class Negative(
    val preview: Bitmap,
) : Shown {
    /** The preview in the memory of the app, where a canvas there needs it. */
    val own: Bitmap by lazy { preview.drawable() }
    private val whole = Lie.whole(preview.width, preview.height)

    /** Null while the preview is enough, and until it is read. */
    var closeUp: CloseUp? by mutableStateOf(null)

    /**
     * What to draw on [canvas] one after the other for a photo of this [size] that [matrix] enlarges [scale] times, the
     * first of it from [all] of the photo. More pixels than it needs would flicker.
     */
    fun piecesOn(
        canvas: Canvas,
        all: Bitmap,
        matrix: Matrix,
        size: PhotoSize,
        scale: Float,
    ): List<Piece> {
        val under = Piece(all, whole)
        val close =
            closeUp?.takeIf { canvas.isHardwareAccelerated && size.isBeyond(preview.width, scale) }
                ?: return listOf(under)
        val piece = Piece(close.bitmap, close.lie)
        return if (piece.fills(canvas, matrix, size)) listOf(piece) else listOf(under, piece)
    }

    override fun drawOn(
        canvas: Canvas,
        matrix: Matrix,
        size: PhotoSize,
        scale: Float,
    ) {
        val all = if (canvas.isHardwareAccelerated) preview else own
        for (piece in piecesOn(canvas, all, matrix, size, scale)) {
            canvas.drawBitmap(piece.bitmap, piece.lie.placed(matrix, size), smooth)
        }
    }
}

/** Whether it leaves nothing of what is drawn on [canvas] to others. */
private fun Piece.fills(
    canvas: Canvas,
    matrix: Matrix,
    size: PhotoSize,
): Boolean {
    val back = Matrix()
    if (!lie.placed(matrix, size).invert(back)) return false
    val seen = RectF(canvas.clipBounds)
    back.mapRect(seen)
    // Rounding may reach over the edge of the photo.
    seen.inset(1f, 1f)
    return RectF(0f, 0f, bitmap.width.toFloat(), bitmap.height.toFloat()).contains(seen)
}

/** Finds the bytes of the table of an imported look, on the server only if it is to `fetch` them. */
internal typealias FindTable = suspend (sha256: String, fetch: Boolean) -> ByteArray?

/** The table of the last look, which is mostly that of the next one too. For one at a time. */
private class LastTable(
    private val find: FindTable,
) : AutoCloseable {
    private var table: LookTable? = null

    suspend fun of(
        colour: Colour,
        fetch: Boolean,
    ): LookTable? {
        val sha256 = LookTable.neededBy(colour.adjustments)
        if (sha256 != table?.sha256) {
            val next = sha256?.let { name -> find(name, fetch)?.let { LookTable.of(name, it) } }
            close()
            table = next
        }
        return table
    }

    override fun close() {
        table?.close()
        table = null
    }
}

/** Shows a photo in other light and colour while they are changed; [plain] is the photo as its file is. */
@Stable
internal class Darkroom(
    val plain: Shown,
    private val find: FindTable,
    private val work: CoroutineContext = Dispatchers.Default,
    private val open: () -> Developer,
) {
    /** The photo in the light and colour it was last given; null before the first. */
    var shown: Shown? by mutableStateOf(null)
        private set

    /** Whether the photo shows without its look because this phone cannot draw that. */
    var isLacking by mutableStateOf(false)
        private set

    /** The last colour that was asked for, and whether [shown] is exactly that. */
    private var newest: Colour? = null
    private var isExact = false
    private val expectsDetail = CompletableDeferred<Unit>()

    /** Has what is needed for a change of detail ready before the first one, which would wait for it. */
    fun expectDetail() {
        expectsDetail.complete(Unit)
    }

    /**
     * Follows [colours], which are [without what comes last][Colour.withoutFinish], until it is cancelled: roughly at
     * once, and exactly once they stay. It does the latter again whenever there are other [pixels] of the photo.
     */
    suspend fun develop(
        colours: Flow<Colour>,
        pixels: Flow<Any?> = flowOf(null),
    ) = withContext(work) {
        val developer = lazy(open)
        try {
            coroutineScope {
                launch {
                    expectsDetail.await()
                    developer.value.prepareDetail()
                }
                launch {
                    LastTable(find).use { table ->
                        colours.conflate().collect {
                            await(it)
                            show(it, developer, table, isExact = false)
                            // More than the screen shows would only make the phone warm.
                            withFrameNanos {}
                        }
                    }
                }
                // Beside the other one, which must not wait for it when the finger moves on.
                launch {
                    LastTable(find).use { table ->
                        combine(colours, pixels) { colour, _ -> colour }.collectLatest {
                            delay(SETTLED)
                            show(it, developer, table, isExact = true)
                        }
                    }
                }
            }
        } finally {
            if (developer.isInitialized()) developer.value.close()
        }
    }

    @Synchronized
    private fun await(colour: Colour) {
        newest = colour
        isExact = false
    }

    private suspend fun show(
        colour: Colour,
        developer: Lazy<Developer>,
        table: LastTable,
        isExact: Boolean,
    ) {
        fun developed(
            colour: Colour,
            table: LookTable?,
        ) = if (colour == Colour.PLAIN) plain else developer.value.develop(colour, table, isExact)

        val whole = developed(colour, table.of(colour, fetch = isExact))
        val picture = whole ?: developed(colour.withoutLook(), null) ?: plain
        synchronized(this) {
            if (newest != colour || (this.isExact && !isExact)) return
            this.isExact = isExact
            isLacking = whole == null
            shown = picture
        }
    }
}

internal fun darkroomOf(
    photo: Negative,
    resources: Resources,
    find: FindTable,
): Darkroom =
    Darkroom(photo, find) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            ShaderDeveloper(photo, resources)
        } else {
            PixelDeveloper(photo)
        }
    }

/** This photo in the memory of the app and in a space that light and colour are drawn in. */
internal fun Bitmap.drawable(): Bitmap {
    val own = if (config == Bitmap.Config.ARGB_8888) this else copy(Bitmap.Config.ARGB_8888, false)
    val space = colorSpace.toDraw()
    if (own.colorSpace == space) return own
    return createBitmap(width, height, colorSpace = space).also { Canvas(it).drawBitmap(own, 0f, 0f, null) }
}

/** Gives one photo different light and colour. */
internal interface Developer : AutoCloseable {
    fun prepareDetail()

    /** Null when it cannot draw [colour] with the [table] there is. Rough ones are asked for one after the other. */
    fun develop(
        colour: Colour,
        table: LookTable?,
        isExact: Boolean,
    ): Shown?
}

internal val Colour.evensLight: Boolean get() = this[Setting.EVEN_LIGHT] > 0

internal val Colour.changesDetail: Boolean
    get() = listOf(Setting.TEXTURE, Setting.CLARITY, Setting.DEHAZE).any { this[it] != 0.0 }

/** Has the processor do it, for phones whose Android does not let an app do so on the graphics chip. */
internal class PixelDeveloper(
    private val negative: Negative,
) : Developer {
    private val photo = negative.own
    private val light = lazy { photo.lightMap() }
    private val detail = lazy { photo.detailMap() }
    private val small = photo.within(QUICK_PIXELS)
    private val source = ByteArray(small.byteCount).also { small.copyPixelsToBuffer(ByteBuffer.wrap(it)) }
    private val pixels = ByteArray(source.size)

    // The screen may still show the last one and be about to show the one before.
    private val pictures =
        List(3) { createBitmap(small.width, small.height, hasAlpha = false, colorSpace = small.colorSpace ?: SRGB) }
    private var turn = 0

    override fun prepareDetail() {
        detail.value
    }

    override fun develop(
        colour: Colour,
        table: LookTable?,
        isExact: Boolean,
    ): Shown? {
        val fineness = if (isExact) Fineness.FINE else Fineness.QUICK
        val even = if (colour.evensLight) light.value else null
        val detail = if (colour.changesDetail) detail.value else null
        return Development.of(colour.adjustments, photo.space, even, detail, table, fineness)?.use {
            Picture(if (isExact) whole(it) else quick(it))
        }
    }

    override fun close() {
        if (light.isInitialized()) light.value.close()
        if (detail.isInitialized()) detail.value.close()
    }

    private fun quick(development: Development): Bitmap {
        source.copyInto(pixels)
        development.draw(pixels, Rows(0, small.height, small.width, small.height))
        turn = (turn + 1) % pictures.size
        // Somebody may still be drawing with it on another thread.
        return pictures[turn].also { synchronized(it) { it.copyPixelsFromBuffer(ByteBuffer.wrap(pixels)) } }
    }

    private fun whole(development: Development): Bitmap =
        (negative.closeUp?.bitmap ?: photo).copy(Bitmap.Config.ARGB_8888, true).also {
            it.develop(development)
            // It may be shown much smaller than it is.
            it.setHasMipMap(true)
        }
}

/** No more than so many [pixels] of this photo. */
private fun Bitmap.within(pixels: Float): Bitmap {
    val scale = sqrt(pixels / (width.toFloat() * height))
    return if (scale >= 1) this else scale((width * scale).roundToInt(), (height * scale).roundToInt())
}
