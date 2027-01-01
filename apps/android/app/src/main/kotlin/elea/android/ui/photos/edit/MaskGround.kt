package elea.android.ui.photos.edit

import android.graphics.Bitmap
import androidx.compose.runtime.Immutable
import androidx.compose.ui.geometry.Offset
import androidx.core.graphics.createBitmap
import elea.core.BrushStroke
import elea.core.Mask
import elea.core.Place
import elea.engine.BrightnessMap
import elea.engine.Brush
import elea.engine.MaskPlaces
import elea.engine.SubjectEdges
import elea.engine.TintMap
import java.nio.ByteBuffer

/** A stroke of the [brush] while a finger draws it along a [path], and that finger. */
@Immutable
internal data class OpenStroke(
    val brush: Brush,
    val radius: Double,
    val path: List<Place>,
    val finger: Finger,
) {
    /** Where on the screen it is, and how wide it paints there. */
    data class Finger(
        val at: Offset,
        val radius: Float,
    )

    /** In no more than so many points; null when there is room for none. */
    fun within(room: Int): BrushStroke? = brush.strokeAlong(path, radius, room)
}

/**
 * Where a [mask] is with the [stroke] that is being drawn in one [shape] of it, which gets no more points than there is
 * [room] for.
 */
internal data class MaskArea(
    val mask: Mask,
    val shape: Int,
    val stroke: OpenStroke?,
    val room: Int,
)

/** What is worked out of a [photo] for its masks, once it is asked for. */
internal class MaskGround(
    private val photo: Bitmap,
) : AutoCloseable {
    private val map = lazy { photo.brightnessMap() }
    private val colours = lazy { photo.tintMap() }
    private val coverages = HashMap<String?, Places>()
    val brightness: BrightnessMap get() = map.value

    /** Null when there is no memory for it. */
    val tints: TintMap? get() = colours.value

    /** Where masks are, for which those of a [subject] need that. */
    fun placesOf(subject: FoundSubject?): MaskPlaces = of(subject).places

    fun edgesOf(subject: FoundSubject): SubjectEdges = checkNotNull(of(subject).edges) { "it has a subject" }

    private fun of(subject: FoundSubject?) =
        synchronized(coverages) {
            coverages.getOrPut(subject?.name) { Places(photo, subject?.let(photo::edgesOf)) }
        }

    private class Places(
        photo: Bitmap,
        val edges: SubjectEdges?,
    ) : AutoCloseable {
        val places = MaskPlaces(photo.width, photo.height, edges)

        override fun close() {
            places.close()
            edges?.close()
        }
    }

    /** How much of a mask is where, for laying a colour over the photo. */
    fun draw(
        area: MaskArea,
        subject: FoundSubject?,
    ): Bitmap {
        val (mask, shape, stroke, room) = area
        val brightness = if (mask.brightness == null) null else brightness
        val tints = if (mask.color == null) null else tints
        val cells = placesOf(subject).area(mask, shape, stroke?.within(room), brightness, tints)
        return createBitmap(cells.width, cells.height, Bitmap.Config.ALPHA_8).also {
            it.copyPixelsFromBuffer(ByteBuffer.wrap(cells.bytes))
        }
    }

    override fun close() {
        listOf(map, colours).filter { it.isInitialized() }.forEach { it.value?.close() }
        coverages.values.forEach { it.close() }
    }
}
