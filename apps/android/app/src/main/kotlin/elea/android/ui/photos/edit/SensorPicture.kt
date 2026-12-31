package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.BlendMode
import android.graphics.Canvas
import android.graphics.Matrix
import android.graphics.Paint
import androidx.core.graphics.createBitmap
import elea.core.Retouch
import elea.core.RetouchSpot
import elea.engine.Part
import elea.engine.Sensor
import elea.store.SensorLight
import java.nio.ByteBuffer

/**
 * The light on the sensor behind a photo, a picture that lies under all of it. Its numbers are no colours but that light
 * in the codes of the server, which Android must not turn into another space. The [rendering] says how the picture of
 * the camera comes from it.
 */
internal class SensorPicture(
    private val codes: Bitmap,
    val rendering: String,
) {
    /** The last spots that were asked for, and the light with them. */
    private var healed = emptyList<RetouchSpot>() to codes

    /** With these [spots], whose light comes from where that of the photo does. In the memory of the app. */
    @Synchronized
    fun with(spots: List<RetouchSpot>): Bitmap {
        val (last, picture) = healed
        if (spots == last) return picture
        val next = codes.retouched(Retouch(spots), picture, Retouch(last))
        healed = spots to next
        return next
    }

    companion object {
        /** What the phone [found] of it; null when there is no memory for it or only a later app can read it. */
        fun of(found: SensorLight.Found): SensorPicture? {
            val sensor = Sensor.of(found.rendering) ?: return null
            sensor.close()
            return try {
                BitmapFactory.decodeFile(found.picture.path)?.let { SensorPicture(it.software(), found.rendering) }
            } catch (_: OutOfMemoryError) {
                null
            }
        }

        private fun Bitmap.software() =
            if (config == Bitmap.Config.ARGB_8888) this else copy(Bitmap.Config.ARGB_8888, false)
    }
}

private val sampling = Paint(Paint.FILTER_BITMAP_FLAG).apply { blendMode = BlendMode.SRC }

/** What this light is behind a [part] of a photo that shows in [width] by [height] pixels, in RGBA. */
internal fun Bitmap.behind(
    part: Part,
    width: Int,
    height: Int,
): ByteArray {
    val cut = createBitmap(part.width, part.height)
    val matrix = Matrix()
    matrix.setScale(width.toFloat() / this.width, height.toFloat() / this.height)
    matrix.postTranslate(-part.left.toFloat(), -part.top.toFloat())
    Canvas(cut).drawBitmap(this, matrix, sampling)
    return ByteArray(cut.byteCount).also { cut.copyPixelsToBuffer(ByteBuffer.wrap(it)) }
}
