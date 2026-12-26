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
import elea.core.PhotoSize
import elea.engine.Colour
import elea.engine.DetailMap
import elea.engine.Development
import elea.engine.Fineness
import elea.engine.LookTable
import elea.engine.Setting
import elea.engine.Space
import elea.engine.Texture
import java.nio.ByteBuffer

/** Has the graphics chip do it, by tables from the same code as on the server. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
internal class ShaderDeveloper(
    private val negative: Negative,
    resources: Resources,
) : Developer {
    private val photo = negative.own
    private val shader =
        RuntimeShader(resources.openRawResource(R.raw.develop).bufferedReader().use { it.readText() }).apply {
            val toLight = photo.space.rgb.transform
            setFloatUniform("luminance", toLight[1], toLight[4], toLight[7])
            setFloatUniform("toSrgb", product(Space.SRGB.rgb.inverseTransform, toLight))
        }
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val map by lazy { photo.lightMap().use { it.texture().toBitmap() } }
    private val detail = lazy { photo.detailMap().use(::DetailBitmaps) }

    override fun prepareDetail() {
        detail.value
    }

    override fun develop(
        colour: Colour,
        table: LookTable?,
        isExact: Boolean,
    ): Shown? {
        val fineness = if (isExact) Fineness.FINE else Fineness.LIVE
        val development =
            Development.of(colour.adjustments, photo.space, light = null, detail = null, table, fineness)
                ?: return null
        return Developed(
            development.use { it.texture().toBitmap() },
            fineness,
            if (colour.evensLight) map else null,
            if (colour.changesDetail) detail.value else null,
            colour,
        )
    }

    override fun close() = Unit

    private inner class Developed(
        private val table: Bitmap,
        private val fineness: Fineness,
        private val map: Bitmap?,
        private val detail: DetailBitmaps?,
        colour: Colour,
    ) : Shown {
        private val evenLight = colour.part(Setting.EVEN_LIGHT)
        private val exposure = colour[Setting.EXPOSURE].toFloat()
        private val amounts =
            listOf(Setting.TEXTURE, Setting.CLARITY, Setting.DEHAZE).map(colour::part).toFloatArray()

        override fun drawOn(
            canvas: Canvas,
            matrix: Matrix,
            size: PhotoSize,
            scale: Float,
        ) {
            // There is one shader for all of them, so each gives it its own numbers.
            shader.setInputBuffer("table", table.toShader(BitmapShader.FILTER_MODE_NEAREST))
            shader.setFloatUniform("tableSize", fineness.size.toFloat())
            // It has to have some maps, also when it does not look at them.
            shader.setMap("map", map ?: table)
            shader.setMap("areas", detail?.areas ?: table)
            shader.setMap("fine", detail?.fine ?: table)
            shader.setFloatUniform("haze", detail?.haze ?: FloatArray(HAZE))
            shader.setFloatUniform("detail", amounts)
            shader.setFloatUniform("evenLight", evenLight)
            shader.setFloatUniform("exposure", exposure)
            for (piece in negative.piecesOn(canvas, photo, matrix, size, scale)) {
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
}

/** Numbers there are of haze. */
private const val HAZE = 4

private class DetailBitmaps(
    map: DetailMap,
) {
    val areas = map.areas().toBitmap()
    val fine = map.fine().toBitmap()
    val haze = map.haze()
}

private fun Colour.part(setting: Setting) = (this[setting] / 100).toFloat()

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
