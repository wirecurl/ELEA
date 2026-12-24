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
import elea.engine.Colour
import elea.engine.Detail
import elea.engine.Development
import elea.engine.LookTable
import elea.engine.Setting
import elea.engine.Space
import elea.engine.Texture
import java.nio.ByteBuffer

/** Has the graphics chip do it, by tables from the same code as on the server. */
@RequiresApi(Build.VERSION_CODES.TIRAMISU)
internal class ShaderDeveloper(
    private val photo: Bitmap,
    resources: Resources,
) : Developer {
    private val shader =
        RuntimeShader(resources.openRawResource(R.raw.develop).bufferedReader().use { it.readText() }).apply {
            setInputBuffer("photo", photo.toShader(BitmapShader.FILTER_MODE_LINEAR))
            setFloatUniform("photoSize", photo.width.toFloat(), photo.height.toFloat())
            val toLight = photo.space.rgb.transform
            setFloatUniform("luminance", toLight[1], toLight[4], toLight[7])
            setFloatUniform("toSrgb", product(Space.SRGB.rgb.inverseTransform, toLight))
        }
    private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
    private val map by lazy { photo.lightMap().use { it.texture().toBitmap() } }

    override fun develop(
        colour: Colour,
        table: LookTable?,
        isExact: Boolean,
    ): Shown? {
        val detail = if (isExact) Detail.FINE else Detail.LIVE
        val development = Development.of(colour.adjustments, photo.space, light = null, table, detail)
        return development
            ?.use {
                it.texture().toBitmap()
            }?.let { Developed(it, detail.size, if (colour.evensLight) map else null, colour) }
    }

    override fun close() = Unit

    private inner class Developed(
        private val table: Bitmap,
        private val size: Int,
        private val map: Bitmap?,
        colour: Colour,
    ) : Shown {
        private val evenLight = (colour[Setting.EVEN_LIGHT] / 100).toFloat()
        private val exposure = colour[Setting.EXPOSURE].toFloat()

        override val width get() = photo.width
        override val height get() = photo.height

        override fun drawOn(
            canvas: Canvas,
            matrix: Matrix,
        ) {
            // There is one shader for all of them, so each gives it its own numbers.
            shader.setInputBuffer("table", table.toShader(BitmapShader.FILTER_MODE_NEAREST))
            shader.setFloatUniform("tableSize", size.toFloat())
            // It has to have some map, also when it does not look at it.
            val map = map ?: table
            shader.setInputBuffer("map", map.toShader(BitmapShader.FILTER_MODE_NEAREST))
            shader.setFloatUniform("mapSize", map.width.toFloat(), map.height.toFloat())
            shader.setFloatUniform("evenLight", evenLight)
            shader.setFloatUniform("exposure", exposure)
            paint.shader = shader
            canvas.withMatrix(matrix) { drawRect(0f, 0f, photo.width.toFloat(), photo.height.toFloat(), paint) }
        }
    }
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
