package elea.android.ui.photos.edit

import android.content.res.Resources
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.RuntimeShader
import android.graphics.Shader
import android.os.Build
import androidx.annotation.RequiresApi
import androidx.core.graphics.createBitmap
import androidx.core.graphics.withMatrix
import elea.android.R
import elea.core.BrightnessRange
import elea.core.Mask
import elea.core.PhotoSize
import elea.engine.Colour
import elea.engine.Coverage
import elea.engine.DetailMap
import elea.engine.Development
import elea.engine.Fineness
import elea.engine.LookTable
import elea.engine.MaskPlaces
import elea.engine.PhotoMasks
import elea.engine.Sensor
import elea.engine.Setting
import elea.engine.Space
import elea.engine.Texture
import elea.engine.get
import elea.engine.rows
import java.nio.ByteBuffer

/** Has the graphics chip do it, by tables from the same code as on the server. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
internal class ShaderDeveloper(
    private val negative: Negative,
    private val behind: SensorPicture?,
    resources: Resources,
) : Developer {
    private val photo = negative.own
    private val sensor = behind?.let { Sensor.of(it.rendering) }

    /** Null without light behind the photo. */
    private val codes by lazy { behind?.with(negative.retouch.spots) }
    private val shader =
        shaderOf(resources).apply {
            val toLight = photo.space.rgb.transform
            setFloatUniform("luminance", toLight[1], toLight[4], toLight[7])
            setFloatUniform("toSrgb", product(Space.SRGB.rgb.inverseTransform, toLight))
        }
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val map by lazy { photo.lightMap().use { it.texture().toBitmap() } }
    private val detail = lazy { photo.detailMap().use(::DetailBitmaps) }
    private val ground = MaskGround(photo)
    private val brightness by lazy { ground.brightness.texture().toBitmap() }
    private val tints by lazy {
        try {
            ground.tints?.texture()?.toBitmap()
        } catch (_: OutOfMemoryError) {
            null
        }
    }
    private val covering = Any()

    /** Where the last masks were, and what the shader reads that from. */
    private var covered: Pair<List<Mask>, Bitmap>? = null

    /** The same for the edges of the last subjects, by their names. */
    private var edged: Pair<List<String>, Bitmap>? = null

    override fun prepareDetail() {
        val _ = detail.value
    }

    override fun prepareTints(): Boolean = tints != null

    override fun develop(
        recipe: Recipe,
        table: LookTable?,
        subjects: List<FoundSubject>,
        isExact: Boolean,
    ): Shown? {
        val (colour, masks) = recipe
        val fineness = if (isExact) Fineness.FINE else Fineness.LIVE
        val places = if (masks.isEmpty()) null else ground.placesWith(subjects)
        val drawn = places?.let { PhotoMasks(masks, it, brightness = null, tints = null) }
        val development =
            colour.run {
                Development
                    .of(adjustments, photo.space, light = null, detail = null, table, fineness, drawn, base, sensor)
            } ?: return null
        return Developed(
            development.use { Tables(it, 1 + masks.size, if (it.isLit) codes else null) },
            fineness,
            if (recipe.evensLight) map else null,
            if (recipe.changesDetail) detail.value else null,
            colour,
            places?.let { drawn(recipe, it, subjects) },
        )
    }

    private fun drawn(
        recipe: Recipe,
        places: MaskPlaces,
        subjects: List<FoundSubject>,
    ) = Masks(
        recipe.masks,
        coverageOf(recipe.masks, places),
        subjects.map { it.name },
        subjects.ifEmpty { null }?.let(::edgesOf),
        if (recipe.hasRanges) brightness else null,
        if (recipe.hasTints) tints else null,
    )

    /** One below the other. */
    private fun edgesOf(subjects: List<FoundSubject>): Bitmap =
        synchronized(covering) {
            val names = subjects.map { it.name }
            edged?.takeIf { it.first == names }?.second
                ?: subjects
                    .map { ground.edgesOf(it).texture() }
                    .run { first().over(drop(1)) }
                    .toBitmap()
                    .also { edged = names to it }
        }

    private fun coverageOf(
        masks: List<Mask>,
        places: MaskPlaces,
    ): Bitmap =
        synchronized(covering) {
            // Whatever else is changed about them is no part of where they are.
            val shapes = masks.map { it.copy(brightness = null, color = null, adjustments = emptyMap()) }
            covered?.takeIf { it.first == shapes }?.second
                ?: shapes.map(places::coverage).toBitmap().also { covered = shapes to it }
        }

    override fun draw(
        area: MaskArea,
        subject: FoundSubject?,
    ): Bitmap = ground.draw(area, subject)

    override fun close() {
        ground.close()
        sensor?.close()
    }

    /** Masks as the shader takes them: red, green and blue are three of them, and then come the next. */
    private class Masks(
        masks: List<Mask>,
        val coverage: Bitmap,
        subjects: List<String>,
        /** Of each of the [subjects], one below the other; null without any. */
        val edges: Bitmap?,
        val brightness: Bitmap?,
        val tints: Bitmap?,
    ) {
        val planes = (masks.size + CHANNELS - 1) / CHANNELS
        val low = FloatArray(MOST_PLANES * CHANNELS)
        val high = FloatArray(MOST_PLANES * CHANNELS) { 1f }

        /** 1 for a range that leaves everything but what it tells. */
        val invertedRanges = FloatArray(MOST_PLANES * CHANNELS)
        val invertedTints = FloatArray(MOST_PLANES * CHANNELS)

        val subjectCount = subjects.size

        /** 1 for a mask that is of the second one. */
        val ofSecond = FloatArray(MOST_PLANES * CHANNELS)

        /** What each adds to the amounts of the photo, those of a plane in the columns of a matrix. */
        val more = FloatArray(MOST_PLANES * COLUMNS * COLUMNS)

        /** For the masks of a plane the first number of the rows of each, then the second and so on. */
        val tinted = FloatArray(MOST_PLANES * CHANNELS * NOWHERE.size)

        init {
            for ((index, mask) in masks.withIndex()) {
                val range = mask.brightness ?: BrightnessRange.ALL
                low[index] = (range.low / 100).toFloat()
                high[index] = (range.high / 100).toFloat()
                if (range.inverted) invertedRanges[index] = 1f
                if (subjects.indexOf(mask.anySubject?.map) == 1) ofSecond[index] = 1f
                val column = (index / CHANNELS * COLUMNS + index % CHANNELS) * COLUMNS
                amountsOf(mask::get).copyInto(more, column)
                val rows = mask.color?.let { if (tints == null) NOWHERE else it.rows } ?: continue
                // Without a map there is nothing of either.
                if (tints != null && mask.color?.inverted == true) invertedTints[index] = 1f
                val first = index / CHANNELS * CHANNELS * rows.size + index % CHANNELS
                rows.forEachIndexed { place, number -> tinted[first + place * CHANNELS] = number }
            }
        }
    }

    private inner class Developed(
        private val tables: Tables,
        private val fineness: Fineness,
        private val map: Bitmap?,
        private val detail: DetailBitmaps?,
        private val colour: Colour,
        private val masks: Masks?,
        private val near: Piece? = null,
    ) : Shown {
        private val evenLight = (colour[Setting.EVEN_LIGHT] / 100).toFloat()
        private val amounts = amountsOf(colour::get)

        override fun closely(excerpt: Excerpt) =
            Developed(tables, fineness, map, detail, colour, masks, near = excerpt.piece)

        override fun drawOn(
            canvas: Canvas,
            matrix: Matrix,
            size: PhotoSize,
            scale: Float,
        ) {
            // There is one shader for all of them, so each gives it its own numbers.
            val table = tables.bitmap
            shader.setInputBuffer("table", table.toShader(BitmapShader.FILTER_MODE_NEAREST))
            shader.setFloatUniform("tableSize", fineness.size.toFloat())
            shader.setIntUniform("tableRows", tables.rows)
            shader.setIntUniform("isLit", if (tables.codes == null) 0 else 1)
            shader.setIntUniform("isRelit", tables.relit.first())
            shader.setFloatUniform("relit", tables.relitMasks)
            // It has to have some maps, also when it does not look at them.
            shader.setMap("map", map ?: table)
            shader.setMap("behind", tables.codes ?: table)
            shader.setMap("areas", detail?.areas ?: table)
            shader.setMap("fine", detail?.fine ?: table)
            shader.setFloatUniform("haze", detail?.haze ?: FloatArray(HAZE))
            shader.setFloatUniform("amounts", amounts)
            shader.setFloatUniform("evenLight", evenLight)
            shader.setMap("brightness", masks?.brightness ?: table)
            shader.setMap("coverage", masks?.coverage ?: table)
            shader.setMap("subjects", masks?.edges ?: table)
            shader.setIntUniform("subjectCount", masks?.subjectCount ?: 0)
            shader.setMap("tints", masks?.tints ?: table)
            shader.setIntUniform("hasTints", if (masks?.tints == null) 0 else 1)
            shader.setIntUniform("planes", masks?.planes ?: 0)
            masks?.run {
                shader.setFloatUniform("low", low)
                shader.setFloatUniform("high", high)
                shader.setFloatUniform("invertedRanges", invertedRanges)
                shader.setFloatUniform("invertedTints", invertedTints)
                shader.setFloatUniform("ofSecond", ofSecond)
                shader.setFloatUniform("more", more)
                shader.setFloatUniform("tinted", tinted)
            }
            for (piece in negative.piecesOn(canvas, photo, matrix, size, scale, near ?: negative.closeUp?.piece)) {
                val (pixels, lie) = piece.bitmap to piece.lie
                shader.setInputBuffer("photo", pixels.toShader(BitmapShader.FILTER_MODE_LINEAR))
                shader.setFloatUniform("corner", lie.corner.x, lie.corner.y)
                shader.setFloatUniform("across", lie.across.x, lie.across.y)
                shader.setFloatUniform("down", lie.down.x, lie.down.y)
                paint.shader = shader
                canvas.withMatrix(lie.placed(matrix, size)) {
                    drawRect(0f, 0f, pixels.width.toFloat(), pixels.height.toFloat(), paint)
                }
            }
        }
    }

    companion object {
        /** Fails with an [IllegalArgumentException] where Android does not take it. */
        fun shaderOf(resources: Resources) =
            RuntimeShader(resources.openRawResource(R.raw.develop).bufferedReader().use { it.readText() })
    }
}

/** Numbers there are of haze. */
private const val HAZE = 4

/** Masks the shader reads from the colours of one place, and the most planes of so many it takes. */
private const val CHANNELS = 3
private const val MOST_PLANES = 3

/** The rows of a range that has no colour in it. */
private val NOWHERE = floatArrayOf(0f, 0f, 2f, 0f, 0f, 0f)

/** Of a matrix of the shader. */
private const val COLUMNS = 4

private class DetailBitmaps(
    map: DetailMap,
) {
    val areas = map.areas().toBitmap()
    val fine = map.fine().toBitmap()
    val haze = map.haze()
}

/** Texture, clarity and dehazing in parts of 1, and exposure in stops. */
private fun amountsOf(value: (Setting) -> Double): FloatArray =
    FloatArray(COLUMNS) { index ->
        val detail = Recipe.DETAILS.getOrNull(index)
        (if (detail == null) value(Setting.EXPOSURE) else value(detail) / 100).toFloat()
    }

/** The first so many tables of a [development] as the shader takes them. */
private class Tables(
    development: Development,
    count: Int,
    /** What it draws the light behind the photo from; null for one that starts from the picture. */
    val codes: Bitmap?,
) {
    /** Of one table. */
    val rows: Int

    /** 1 for each table before which that light is changed. */
    val relit: List<Int>

    /** The same for those of the masks, as [ShaderDeveloper] has these. */
    val relitMasks: FloatArray

    /** Side by side, and below those what changes the light before each of them. */
    val bitmap: Bitmap

    init {
        val tables = List(count) { development.texture(it) }
        val relights = List(count) { development.relight(it) }
        val (width, height) = tables.first().run { width to height }
        rows = height
        relit = relights.map { if (it == null) 0 else 1 }
        relitMasks = FloatArray(MOST_PLANES * CHANNELS) { relit.getOrElse(it + 1) { 0 }.toFloat() }
        val all = if (1 in relit) listOf(tables, relights) else listOf(tables)
        bitmap = createBitmap(width * count, height * all.size, Bitmap.Config.RGBA_F16)
        val canvas = Canvas(bitmap)
        all.forEachIndexed { row, textures ->
            textures.forEachIndexed { index, texture ->
                texture?.let {
                    canvas.drawBitmap(it.toBitmap(), (index * width).toFloat(), (row * height).toFloat(), copying)
                }
            }
        }
    }
}

/**
 * Three masks in the colours of each plane, one plane below the other. If one is of a subject, they are there twice: on
 * the left without that, and on the right with all of it everywhere.
 */
private fun List<Coverage>.toBitmap(): Bitmap {
    val without = map { it.without }
    val ends = if (all { it.with == null }) listOf(without) else listOf(without, map { it.with ?: it.without })
    val (width, height) = without.first().run { width to height }
    val across = width * ends.size
    val down = (size + CHANNELS - 1) / CHANNELS * height
    val texels = ByteArray(across * down * Int.SIZE_BYTES)
    ends.forEachIndexed { end, masks ->
        masks.forEachIndexed { index, mask ->
            val first = (index / CHANNELS * height * across + end * width) * Int.SIZE_BYTES + index % CHANNELS
            mask.bytes.forEachIndexed { cell, covered ->
                texels[first + (cell / width * across + cell % width) * Int.SIZE_BYTES] = covered
            }
        }
    }
    for (alpha in Int.SIZE_BYTES - 1 until texels.size step Int.SIZE_BYTES) texels[alpha] = -1
    return createBitmap(across, down).also { it.copyPixelsFromBuffer(ByteBuffer.wrap(texels)) }
}

/** Has the shader find the [map] of a photo between the middles of its cells. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
private fun RuntimeShader.setMap(
    name: String,
    map: Bitmap,
) {
    setInputBuffer(name, map.toShader(BitmapShader.FILTER_MODE_LINEAR))
    setFloatUniform("${name}Size", map.width.toFloat(), map.height.toFloat())
}

@RequiresApi(Build.VERSION_CODES.TIRAMISU)
private fun Bitmap.toShader(filter: Int) =
    BitmapShader(this, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).also { it.filterMode = filter }

private fun Texture.toBitmap(): Bitmap =
    createBitmap(width, height, Bitmap.Config.RGBA_F16).also { it.copyPixelsFromBuffer(ByteBuffer.wrap(texels)) }

/** The matrix that does what [before] does and then what [after] does, all three column by column. */
private fun product(
    after: FloatArray,
    before: FloatArray,
) = FloatArray(9) { place ->
    val (column, row) = place / 3 to place % 3
    (0..2).sumOf { (after[it * 3 + row] * before[column * 3 + it]).toDouble() }.toFloat()
}
