package elea.android.ui.photos.edit

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.ImageDecoder
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Shader
import android.util.Size
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withTranslation
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.decoding
import elea.android.ui.photos.unlessUnreadable
import elea.android.ui.photos.versions.isAlike
import elea.core.Mask
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Projection
import elea.core.Retouch
import elea.core.subjects
import elea.engine.Colour
import elea.engine.Development
import elea.engine.LookTable
import elea.engine.MaskPlaces
import elea.engine.PhotoMasks
import elea.engine.Sensor
import elea.store.EditLight
import elea.store.EditPainter
import elea.store.PhoneFile
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sqrt

private const val QUALITY = 90

/** The most pixels to decode, 50 MB, however little is cut out of them: four photos are drawn at once. */
private const val PIXELS = 12_600_000

/** Draws edits with Android's own means, from pictures that need not be larger than what comes of them. */
internal class BitmapPainter(
    context: Context,
) : EditPainter {
    private val resolver = context.contentResolver

    override fun knows(colour: String): Boolean = Development.knows(Colour.of(colour).adjustments)

    override fun isSame(
        one: String,
        other: String,
    ): Boolean = isAlike(one, other)

    override fun unknownOf(state: String): String? = elea.engine.unknownOf(state)

    override fun copied(
        colour: String,
        had: String,
        masks: List<Mask>,
        hasRaw: Boolean,
    ): String = Colour.of(colour).copiedTo(Colour.of(had), masks, hasRaw).text

    override suspend fun isWide(file: PhoneFile): Boolean = PhoneImages.isWide(resolver, file) == true

    override suspend fun draw(
        file: File,
        retouch: Retouch,
        edit: PhotoEdit,
        light: EditLight?,
        side: Int,
    ) = draw(ImageDecoder.createSource(file), retouch, edit, light, side)

    override suspend fun draw(
        file: PhoneFile,
        retouch: Retouch,
        edit: PhotoEdit,
        light: EditLight?,
        side: Int,
    ) = draw(PhoneImages.sourceOf(resolver, file), retouch, edit, light, side)

    private suspend fun draw(
        source: ImageDecoder.Source,
        retouch: Retouch,
        edit: PhotoEdit,
        light: EditLight?,
        side: Int,
    ): ByteArray? =
        withContext(decoding) {
            val isChanged = light != null || !retouch.isEmpty
            val colour = light?.let { Colour.of(it.colour) }
            unlessUnreadable { decode(source, edit, side, isChanged) }?.let { decoded ->
                if (!retouch.isEmpty) decoded.retouch(retouch)
                if (light != null && colour != null) {
                    decoded.refine(colour.adjustments, scale = decoded.scaleTo(light.longest))
                }
                (if (light == null || colour == null) decoded else lit(decoded, retouch, light, colour))?.let { photo ->
                    val jpeg = ByteArrayOutputStream()
                    val picture = paint(photo, edit, side)
                    colour?.let { picture.finish(it.adjustments) }
                    picture.compress(Bitmap.CompressFormat.JPEG, QUALITY, jpeg)
                    jpeg.toByteArray()
                }
            }
        }

    /** The whole photo, as small as leaves the picture its [side], and so that it can be changed if it is to be. */
    private fun decode(
        source: ImageDecoder.Source,
        edit: PhotoEdit,
        side: Int,
        isChanged: Boolean,
    ): Bitmap {
        val decoded =
            ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
                val size = PhotoSize(info.size.width, info.size.height)
                val picture = edit.sizeOf(size)
                val sample = (max(picture.width, picture.height) / (side * edit.mostEnlarged(size))).toInt()
                decoder.setTargetSampleSize(max(sample, sampleWithin(PIXELS, info.size)))
                if (isChanged) {
                    decoder.setTargetColorSpace(info.colorSpace.toDraw())
                    decoder.isMutableRequired = true
                }
                // A canvas of the phone's memory cannot draw what lies in that of the graphics chip.
                decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            }
        val isPlain = !isChanged || decoded.config == Bitmap.Config.ARGB_8888
        return if (isPlain) decoded else decoded.copy(Bitmap.Config.ARGB_8888, true)
    }

    /**
     * The whole photo with its [retouch], which what depends on a place goes by, in the [light] and [colour] of an edit;
     * null when they cannot be drawn. A vignette and grain come later.
     */
    private fun lit(
        photo: Bitmap,
        retouch: Retouch,
        light: EditLight,
        colour: Colour,
    ): Bitmap? {
        val adjustments = colour.adjustments
        val recipe = Recipe(masks = light.masks.filterNot { it.isNeutral })
        val subjects =
            recipe.masks.subjects.map { (name) ->
                light.maps[name]?.let { FoundSubject.of(name, it) } ?: return null
            }
        val open = ArrayList<AutoCloseable>()

        fun <T : AutoCloseable> T.closedLater() = also(open::add)
        return try {
            val look = LookTable.neededBy(adjustments)?.let { sha256 -> light.table?.let { LookTable.of(sha256, it) } }
            look?.closedLater()
            val even = if (Development.needsLight(adjustments)) photo.lightMap().closedLater() else null
            val needsDetail = Development.needsDetail(adjustments) || recipe.changesDetail
            val detail = if (needsDetail) photo.detailMap().closedLater() else null
            val brightness = if (recipe.hasRanges) photo.brightnessMap().closedLater() else null
            val tints = if (recipe.hasTints) photo.tintMap()?.closedLater() ?: return null else null
            val masks =
                recipe.masks.ifEmpty { null }?.let {
                    val places = MaskPlaces(photo.width, photo.height).closedLater()
                    for (subject in subjects) places.learn(subject.name, photo.edgesOf(subject).closedLater())
                    PhotoMasks(it, places, brightness, tints)
                }
            val behind = light.sensor?.let(SensorPicture::of)
            val sensor = behind?.let { Sensor.of(it.rendering) }?.closedLater()
            Development
                .of(adjustments, photo.space, even, detail, look, masks = masks, base = colour.base, sensor = sensor)
                ?.use { photo.develop(it, behind?.with(retouch.spots)) }
                ?.let { photo }
        } finally {
            open.forEach { it.close() }
        }
    }

    private fun paint(
        photo: Bitmap,
        edit: PhotoEdit,
        side: Int,
    ): Bitmap {
        val size = PhotoSize(photo.width, photo.height)
        val crop = edit.cropOf(size.turned(edit.quarterTurns))
        val scale = min(side / max(crop.width, crop.height).toFloat(), 1f)
        val (width, height) = listOf(crop.width, crop.height).map { max((it * scale).roundToInt(), 1) }
        val space = photo.colorSpace ?: SRGB
        val picture = createBitmap(width, height, hasAlpha = false, colorSpace = space)
        val matrix = edit.projection(size).toMatrix()
        matrix.postTranslate(-crop.left.toFloat(), -crop.top.toFloat())
        matrix.postScale(width / crop.width.toFloat(), height / crop.height.toFloat())
        // Repeats the outermost pixels where rounding reaches over the edge, as the server does.
        val shader = BitmapShader(photo, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP)
        shader.setLocalMatrix(matrix)
        val paint = Paint(Paint.FILTER_BITMAP_FLAG)
        paint.shader = shader
        if (edit.perspective.isNeutral) Canvas(picture).drawPaint(paint) else picture.drawFine(paint)
        return picture
    }

    /** Fills this with [paint], four points for a pixel: a perspective leaves out rows and columns where it shrinks. */
    private fun Bitmap.drawFine(paint: Paint) {
        val strip = createBitmap(2 * width, 2 * min(STRIP, height), hasAlpha = false, colorSpace = colorSpace ?: SRGB)
        val (fine, canvas) = Canvas(strip) to Canvas(this)
        val filter = Paint(Paint.FILTER_BITMAP_FLAG)
        for (first in 0 until height step STRIP) {
            fine.withTranslation(y = -2f * first) {
                scale(2f, 2f)
                drawPaint(paint)
            }
            canvas.withTranslation(y = first.toFloat()) {
                scale(0.5f, 0.5f)
                drawBitmap(strip, 0f, 0f, filter)
            }
        }
        strip.recycle()
    }
}

/** How large this is beside a file whose longer side has so many pixels, or 0 if nobody knows. */
private fun Bitmap.scaleTo(longest: Int): Double =
    if (longest > 0) min(max(width, height) / longest.toDouble(), 1.0) else 1.0

/** By how much to shrink each side of an image of this [size] so that no more than [pixels] are left. */
private fun sampleWithin(
    pixels: Int,
    size: Size,
): Int = ceil(sqrt(size.width.toDouble() * size.height / pixels)).toInt()

internal fun Projection.toMatrix(): Matrix = Matrix().apply { setValues(numbers.map(Double::toFloat).toFloatArray()) }
