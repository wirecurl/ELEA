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

/**
 * Each takes some megabytes, and a photo can have ten persons. Never fewer than can be drawn at the same time: two each
 * for what the photo was and what it becomes, and one that is shown.
 */
private const val MOST_EDGES = 6

/** What is worked out of a [photo] for its masks, once it is asked for. */
internal class MaskGround(
    private val photo: Bitmap,
) : AutoCloseable {
    private val map = lazy { photo.brightnessMap() }
    private val colours = lazy { photo.tintMap() }
    private val places = MaskPlaces(photo.width, photo.height)

    /** Those of the subjects that [places] knows, by their names, the one used last at the end. */
    private val edges =
        object : LinkedHashMap<String, SubjectEdges>(MOST_EDGES, 0.75f, true) {
            override fun removeEldestEntry(eldest: Map.Entry<String, SubjectEdges>): Boolean {
                if (size <= MOST_EDGES) return false
                places.forget(eldest.key)
                eldest.value.close()
                return true
            }
        }
    val brightness: BrightnessMap get() = map.value

    /** Null when there is no memory for it. */
    val tints: TintMap? get() = colours.value

    /** Where masks are, also those of these [subjects]. */
    fun placesWith(subjects: List<FoundSubject>): MaskPlaces {
        subjects.forEach(::edgesOf)
        return places
    }

    fun edgesOf(subject: FoundSubject): SubjectEdges =
        synchronized(edges) {
            edges.getOrPut(subject.name) { photo.edgesOf(subject).also { places.learn(subject.name, it) } }
        }

    /** How much of a mask is where, for laying a colour over the photo. */
    fun draw(
        area: MaskArea,
        subject: FoundSubject?,
    ): Bitmap {
        val (mask, shape, stroke, room) = area
        val brightness = if (mask.brightness == null) null else brightness
        val tints = if (mask.color == null) null else tints
        val cells = placesWith(listOfNotNull(subject)).area(mask, shape, stroke?.within(room), brightness, tints)
        return createBitmap(cells.width, cells.height, Bitmap.Config.ALPHA_8).also {
            it.copyPixelsFromBuffer(ByteBuffer.wrap(cells.bytes))
        }
    }

    override fun close() {
        listOf(map, colours).filter { it.isInitialized() }.forEach { it.value?.close() }
        places.close()
        edges.values.forEach { it.close() }
    }
}
