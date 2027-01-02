package elea.android.ui.photos.edit

import android.content.res.Resources
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RectF
import android.os.Build
import android.util.Log
import androidx.annotation.StringRes
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.withFrameNanos
import androidx.compose.ui.geometry.Offset
import androidx.core.graphics.createBitmap
import androidx.core.graphics.scale
import elea.android.R
import elea.core.Mask
import elea.core.PhotoSize
import elea.core.Retouch
import elea.core.subjects
import elea.engine.Colour
import elea.engine.Development
import elea.engine.Fineness
import elea.engine.LookTable
import elea.engine.Part
import elea.engine.PhotoMasks
import elea.engine.Rows
import elea.engine.Sensor
import elea.engine.Setting
import elea.engine.changesDetail
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock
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

    /** The same with an [excerpt] of the photo in place of what it has of more pixels. May take a while. */
    fun closely(excerpt: Excerpt): Shown = this
}

/** Has the [matrix] of a photo of this [size] begin at the pixels of an image that lies on it so. */
internal fun Lie.placed(
    matrix: Matrix,
    size: PhotoSize,
) = Matrix(matrix).also { it.preConcat(matrix(size)) }

/** A photo as [bitmap] has it. [develop] has an excerpt look alike, or gives null when it cannot any more. */
internal class Picture(
    private val bitmap: Bitmap,
    private val develop: (Excerpt) -> Excerpt?,
) : Shown {
    override fun drawOn(
        canvas: Canvas,
        matrix: Matrix,
        size: PhotoSize,
        scale: Float,
    ) = synchronized(bitmap) {
        canvas.drawBitmap(bitmap, Lie.whole(bitmap.width, bitmap.height).placed(matrix, size), smooth)
    }

    override fun closely(excerpt: Excerpt): Shown {
        val near = develop(excerpt)?.piece ?: return this
        return Shown { canvas, matrix, size, scale ->
            drawOn(canvas, matrix, size, scale)
            canvas.drawBitmap(near.bitmap, near.lie.placed(matrix, size), smooth)
        }
    }
}

/** An image and how it [lies][lie] on the photo that it is, or that it is a part of. */
internal class Piece(
    val bitmap: Bitmap,
    val lie: Lie,
)

/** The pixels [at] a part of a photo that shows in so many of a [size]. */
internal class Excerpt(
    val bitmap: Bitmap,
    val at: Part,
    val size: PhotoSize,
) {
    val piece: Piece
        get() {
            val whole = Lie.whole(size.width, size.height)
            return Piece(bitmap, whole.copy(corner = Offset(at.left * whole.across.x, at.top * whole.down.y)))
        }
}

/**
 * The photo in the light and colour of its file, with the [retouch] that is drawn on it: a [preview] of it and, once
 * that is enlarged, a [closeUp] of what the screen shows.
 */
@Stable
internal class Negative(
    val preview: Bitmap,
    val retouch: Retouch = Retouch.NONE,
    own: Bitmap? = null,
    /** What this is with its noise and sharpness; null for itself. */
    val unrefined: Negative? = null,
    /** What this is with its [retouch]; null for itself. */
    val unretouched: Negative? = null,
) : Shown {
    /** The preview in the memory of the app, where a canvas there needs it. */
    val own: Bitmap by lazy { own ?: preview.drawable() }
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
        near: Piece? = closeUp?.piece,
    ): List<Piece> {
        val under = Piece(all, whole)
        val piece =
            near?.takeIf { canvas.isHardwareAccelerated && size.isBeyond(preview.width, scale) }
                ?: return listOf(under)
        return if (piece.fills(canvas, matrix, size)) listOf(piece) else listOf(under, piece)
    }

    override fun drawOn(
        canvas: Canvas,
        matrix: Matrix,
        size: PhotoSize,
        scale: Float,
    ) = draw(canvas, matrix, size, scale, closeUp?.piece)

    override fun closely(excerpt: Excerpt): Shown {
        val near = excerpt.piece
        return Shown { canvas, matrix, size, scale -> draw(canvas, matrix, size, scale, near) }
    }

    private fun draw(
        canvas: Canvas,
        matrix: Matrix,
        size: PhotoSize,
        scale: Float,
        near: Piece?,
    ) {
        val all = if (canvas.isHardwareAccelerated) preview else own
        for (piece in piecesOn(canvas, all, matrix, size, scale, near)) {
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

/** What of an edit does not show, and why. */
internal enum class Lack(
    @StringRes val text: Int,
) {
    /** This phone cannot draw all of it. */
    LOOK(R.string.edit_light_stays),

    /** A newer app changed light and colour in ways this one does not know. */
    LATER(R.string.edit_light_later),

    /** The map of a subject that its masks are of cannot be had. */
    SUBJECT(R.string.edit_subject_missing),

    /** That of the chosen mask cannot be had, which the photo itself does not need. */
    AREA(R.string.edit_mask_area_missing),
}

/** What light and colour a photo gets: all of it by its [colour], and parts of it by its [masks] besides. */
internal data class Recipe(
    val colour: Colour = Colour.PLAIN,
    val masks: List<Mask> = emptyList(),
) {
    val isPlain: Boolean get() = colour == Colour.PLAIN && masks.isEmpty()
    val evensLight: Boolean get() = colour[Setting.EVEN_LIGHT] > 0
    val changesDetail: Boolean
        get() = DETAILS.any { colour[it] != 0.0 } || masks.any { it.changesDetail }

    /** Whether a mask is only where the photo is so bright. */
    val hasRanges: Boolean get() = masks.any { it.brightness != null }

    /** Whether one is only where the photo has such a colour. */
    val hasTints: Boolean get() = masks.any { it.color != null }

    companion object {
        /** What of the detail of a photo can be changed, as the shader has it. */
        val DETAILS = listOf(Setting.TEXTURE, Setting.CLARITY, Setting.DEHAZE)
    }
}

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

/** Shows a photo in other light and colour while they are changed. */
@Stable
internal class Darkroom(
    private val find: FindTable,
    private val findSubject: FindSubject,
    private val work: CoroutineContext = Dispatchers.Default,
) {
    /** The photo in its own; null before the first. */
    var plain: Shown? by mutableStateOf(null)
        private set

    /** The photo in the light and colour it was last given; null before the first. */
    var shown: Shown? by mutableStateOf(null)
        private set

    /** Why the photo shows without some of its recipe; null when it does not. */
    var lacking: Lack? by mutableStateOf(null)
        private set

    /** Whether the map for the [area] that was last asked for cannot be had. */
    private var lacksArea by mutableStateOf(false)

    /** Why that does not show; null when it does, and when [lacking] says it already. */
    val lackingOfArea: Lack? get() = Lack.AREA.takeIf { lacksArea && lacking != Lack.SUBJECT }

    /** The subjects that masks were of, by their names. */
    private val known = MutableStateFlow<Map<String, FoundSubject>>(emptyMap())
    val subjects: Collection<FoundSubject> get() = known.value.values

    /** Held while one is fetched, for the photo and the [area] mostly need the same. */
    private val fetching = Mutex()

    /** The one that came only after the photo had been shown without it. */
    private val late = MutableStateFlow<FoundSubject?>(null)

    /** The photo as it was last [shown], with the last excerpt; null without one. */
    var near: Shown? by mutableStateOf(null)
        private set

    /** Where the mask is that was last asked for, as [Developer.draw] has it. */
    var area: Bitmap? by mutableStateOf(null)
        private set

    /** The last recipe that was asked for, and whether [shown] is exactly that. */
    private var newest: Recipe? = null
    private var isExact = false
    private val expectsDetail = CompletableDeferred<Unit>()
    private val expectsTints = CompletableDeferred<Unit>()

    /** What came of that; null until then. */
    private val tints = MutableStateFlow<Boolean?>(null)

    /** Has what is needed for a change of detail ready before the first one, which would wait for it. */
    fun expectDetail() {
        expectsDetail.complete(Unit)
    }

    /** Has what the colour ranges of masks go by ready, and tells whether there is memory for it. */
    suspend fun canTint(): Boolean {
        expectsTints.complete(Unit)
        return tints.filterNotNull().first()
    }

    /**
     * Follows [recipes], which are [without what comes last][Step.recipe], until it is cancelled: roughly at once, and
     * exactly once they stay. It does the latter again whenever there are other [pixels] of the [photo]. Of
     * the [areas] it draws the last one, and of the [excerpts] it shows the last one [near]. What it has [shown] of another
     * photo stays until it has something of this one. Without all of the edit the photo is the [untouched] one.
     */
    suspend fun develop(
        photo: Shown,
        open: () -> Developer,
        recipes: Flow<Recipe>,
        pixels: Flow<Any?> = flowOf(null),
        areas: Flow<MaskArea?> = flowOf(null),
        excerpts: Flow<Excerpt?> = flowOf(null),
        untouched: Shown = photo,
    ) = withContext(work) {
        val developer = lazy(open)
        // What another developer has shown cannot show an excerpt any more.
        val made = MutableStateFlow<Shown?>(null)
        plain = untouched
        try {
            coroutineScope {
                launch {
                    expectsDetail.await()
                    developer.value.prepareDetail()
                }
                launch {
                    expectsTints.await()
                    tints.value = developer.value.prepareTints()
                }
                launch {
                    LastTable(find).use { table ->
                        recipes.conflate().collect {
                            await(it)
                            show(it, photo, developer, table, isExact = false)?.let { shown -> made.value = shown }
                            // More than the screen shows would only make the phone warm.
                            withFrameNanos {}
                        }
                    }
                }
                launch {
                    combine(areas, known, ::Pair).conflate().collect { (wanted, known) ->
                        area = wanted?.let { draw(it, known, developer.value) }
                        withFrameNanos {}
                    }
                }
                // Beside it, as no other mask and no stroke is to wait for the server.
                launch { areas.map { it?.mask?.anySubject?.map }.distinctUntilChanged().collectLatest(::findForArea) }
                // Beside the other one, which must not wait for it when the finger moves on.
                launch {
                    LastTable(find).use { table ->
                        combine(recipes, pixels, late) { recipe, _, _ -> recipe }.collectLatest {
                            delay(SETTLED)
                            show(it, photo, developer, table, isExact = true)?.let { shown -> made.value = shown }
                        }
                    }
                }
                launch {
                    combine(made, excerpts, ::Pair).conflate().collect { (shown, excerpt) ->
                        if (excerpt == null) {
                            near = null
                        } else if (shown != null) {
                            near = shown.closely(excerpt)
                            withFrameNanos {}
                        }
                    }
                }
            }
        } finally {
            area = null
            lacksArea = false
            if (developer.isInitialized()) developer.value.close()
        }
    }

    /** Null for one of a subject that is not [known]. */
    private fun draw(
        area: MaskArea,
        known: Map<String, FoundSubject>,
        developer: Developer,
    ): Bitmap? {
        val name = area.mask.anySubject?.map ?: return developer.draw(area, null)
        return known[name]?.let { developer.draw(area, it) }
    }

    /** Has the subject with this [name] there for the [area], of which the photo may show nothing yet. */
    private suspend fun findForArea(name: String?) {
        lacksArea = false
        if (name == null) return
        val found = subjectOf(name, fetch = true)
        lacksArea = found == null
        if (found != null && lacking == Lack.SUBJECT) late.value = found
    }

    /** Null when it cannot be had. */
    private suspend fun subjectOf(
        name: String,
        fetch: Boolean,
    ): FoundSubject? {
        suspend fun find() =
            known.value[name] ?: findSubject(name, fetch)?.also { known.update { all -> all + (name to it) } }
        return known.value[name] ?: if (fetch) fetching.withLock { find() } else find()
    }

    @Synchronized
    private fun await(recipe: Recipe) {
        newest = recipe
        isExact = false
    }

    /** What it now shows; null when it does not show this any more. */
    private suspend fun show(
        recipe: Recipe,
        plain: Shown,
        developer: Lazy<Developer>,
        table: LastTable,
        isExact: Boolean,
    ): Shown? {
        val names = recipe.masks.subjects.map { it.map }
        val subjects = names.mapNotNull { subjectOf(it, fetch = isExact) }
        val lacksSubject = subjects.size < names.size
        // What shows stays until it is sure that there is none.
        if (lacksSubject && !isExact) return null

        fun developed(
            recipe: Recipe,
            table: LookTable?,
        ) = when {
            recipe.isPlain -> plain
            lacksSubject -> null
            else -> developer.value.develop(recipe, table, subjects, isExact)
        }

        val whole = developed(recipe, table.of(recipe.colour, fetch = isExact))
        val picture = whole ?: developed(recipe.copy(colour = recipe.colour.withoutLook()), null) ?: plain
        synchronized(this) {
            if (newest != recipe || (this.isExact && !isExact)) return null
            this.isExact = isExact
            lacking =
                when {
                    lacksSubject -> Lack.SUBJECT
                    whole == null -> Lack.LOOK
                    else -> null
                }
            shown = picture
        }
        return picture
    }
}

/**
 * Whether light and colour are drawn by the graphics chip with each frame, which Android lets an app do from 13 on. The log
 * tells if it does not take the shader.
 */
internal fun drawsLive(resources: Resources): Boolean {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.TIRAMISU) return false
    return try {
        ShaderDeveloper.shaderOf(resources)
        true
    } catch (e: IllegalArgumentException) {
        Log.e("Darkroom", "cannot draw on the graphics chip", e)
        false
    }
}

/** Has the graphics chip draw the [photo] if it [is to][isLive], from the [light] behind it where the edit does. */
internal fun developerOf(
    photo: Negative,
    light: SensorPicture?,
    isLive: Boolean,
    resources: Resources,
): Developer =
    if (isLive && Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
        ShaderDeveloper(photo, light, resources)
    } else {
        PixelDeveloper(photo, light)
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

    /** Whether there is memory for it. Without it a mask with a range of colours does nothing. */
    fun prepareTints(): Boolean

    /**
     * Null when it cannot draw [recipe] with the [table] there is. All [subjects] that its masks are of come with it.
     * Rough ones are asked for one after the other.
     */
    fun develop(
        recipe: Recipe,
        table: LookTable?,
        subjects: List<FoundSubject>,
        isExact: Boolean,
    ): Shown?

    /** How much of a mask is where on the photo, as the alpha of a picture of all of it. */
    fun draw(
        area: MaskArea,
        subject: FoundSubject?,
    ): Bitmap
}

/** Has the processor do it, for phones whose Android does not let an app do so on the graphics chip. */
internal class PixelDeveloper(
    private val negative: Negative,
    private val behind: SensorPicture? = null,
) : Developer {
    private val photo = negative.own
    private val sensor = behind?.let { Sensor.of(it.rendering) }

    /** Null without light behind the photo. */
    private val codes by lazy { behind?.with(negative.retouch.spots) }
    private val light = lazy { photo.lightMap() }
    private val detail = lazy { photo.detailMap() }
    private val ground = MaskGround(photo)
    private val small = photo.within(QUICK_PIXELS)
    private val source = ByteArray(small.byteCount).also { small.copyPixelsToBuffer(ByteBuffer.wrap(it)) }
    private val pixels = ByteArray(source.size)
    private val smallCodes by lazy {
        codes?.behind(Part(0, 0, small.width, small.height), small.width, small.height)
    }

    // The screen may still show the last one and be about to show the one before.
    private val pictures =
        List(3) { createBitmap(small.width, small.height, hasAlpha = false, colorSpace = small.colorSpace ?: SRGB) }
    private var turn = 0

    /** What the last recipe does, by which excerpts are drawn; null before the first and once it is closed. */
    private var last: Development? = null
    private var isClosed = false

    override fun prepareDetail() {
        val _ = detail.value
    }

    override fun prepareTints(): Boolean = ground.tints != null

    override fun develop(
        recipe: Recipe,
        table: LookTable?,
        subjects: List<FoundSubject>,
        isExact: Boolean,
    ): Shown? {
        val fineness = if (isExact) Fineness.FINE else Fineness.QUICK
        val even = if (recipe.evensLight) light.value else null
        val detail = if (recipe.changesDetail) detail.value else null
        val brightness = if (recipe.hasRanges) ground.brightness else null
        val tints = if (recipe.hasTints) ground.tints else null
        val masks =
            recipe.masks.ifEmpty { null }?.let {
                PhotoMasks(it, ground.placesWith(subjects), brightness, tints)
            }
        val development =
            recipe.colour.run {
                Development.of(adjustments, photo.space, even, detail, table, fineness, masks, base, sensor)
            } ?: return null
        val picture = if (isExact) whole(development) else quick(development)
        keep(development)
        return Picture(picture, ::develop)
    }

    @Synchronized
    private fun keep(development: Development) {
        last?.close()
        last = development.takeUnless { isClosed }
        if (isClosed) development.close()
    }

    @Synchronized
    private fun develop(excerpt: Excerpt): Excerpt? = last?.let { excerpt.developed(it, codes) }

    override fun draw(
        area: MaskArea,
        subject: FoundSubject?,
    ): Bitmap = ground.draw(area, subject)

    @Synchronized
    override fun close() {
        isClosed = true
        last?.close()
        last = null
        listOf(light, detail).filter { it.isInitialized() }.forEach { it.value.close() }
        ground.close()
        sensor?.close()
    }

    private fun quick(development: Development): Bitmap {
        source.copyInto(pixels)
        development.draw(
            pixels,
            Rows(0, small.height, small.width, small.height),
            if (development.isLit) smallCodes else null,
        )
        turn = (turn + 1) % pictures.size
        // Somebody may still be drawing with it on another thread.
        return pictures[turn].also { synchronized(it) { it.copyPixelsFromBuffer(ByteBuffer.wrap(pixels)) } }
    }

    private fun whole(development: Development): Bitmap =
        // A close-up of a part, which a shader would draw, is no photo.
        (negative.closeUp?.takeIf { it.start == null }?.bitmap ?: photo).copy(Bitmap.Config.ARGB_8888, true).also {
            it.develop(development, codes)
            // It may be shown much smaller than it is.
            it.setHasMipMap(true)
        }
}

/** No more than so many [pixels] of this photo. */
private fun Bitmap.within(pixels: Float): Bitmap {
    val scale = sqrt(pixels / (width.toFloat() * height))
    return if (scale >= 1) this else scale((width * scale).roundToInt(), (height * scale).roundToInt())
}
