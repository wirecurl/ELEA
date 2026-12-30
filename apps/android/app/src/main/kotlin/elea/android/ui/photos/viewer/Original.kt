package elea.android.ui.photos.viewer

import elea.core.Area
import elea.core.PhotoEdit
import elea.core.PhotoSize

/** Another picture of a photo than the edited one it otherwise shows as, seen in the place of that. */
internal sealed interface Instead {
    val aspect: Float

    /**
     * What shows of this, in the room of the [edited] picture, the part that [zoom] shows of that: at the same spot, as
     * large. A picture that fits stays so.
     */
    fun zoomFrom(
        edited: Frame,
        zoom: Zoom,
    ): Zoom

    /** The way back from [zoomFrom]. */
    fun zoomTo(
        edited: Frame,
        zoom: Zoom,
    ): Zoom
}

/** A photo as it was taken, and the [edit] in the picture that otherwise shows of it. */
internal data class Original(
    val size: PhotoSize,
    val edit: PhotoEdit,
) : Instead {
    override val aspect: Float get() = size.width / size.height.toFloat()

    override fun zoomFrom(
        edited: Frame,
        zoom: Zoom,
    ): Zoom {
        val frame = edited.copy(aspect = aspect)
        if (zoom.isFit || frame.fitted.isEmpty()) return Zoom()
        val spot = edit.partAt(Area(zoom.x.toDouble(), zoom.y.toDouble(), 0.0, 0.0), size)
        val larger = edit.enlargementAt(spot, size)
        val scale = zoom.scale * larger * edited.fitted.width / editedWidth * size.width / frame.fitted.width
        return frame.clamp(Zoom(scale.toFloat(), spot.left.toFloat(), spot.top.toFloat()))
    }

    override fun zoomTo(
        edited: Frame,
        zoom: Zoom,
    ): Zoom {
        val frame = edited.copy(aspect = aspect)
        if (zoom.isFit || edited.fitted.isEmpty()) return Zoom()
        val place = Area(zoom.x.toDouble(), zoom.y.toDouble(), 0.0, 0.0)
        val spot = edit.placeOf(place, size)
        val larger = edit.enlargementAt(place, size)
        val scale = zoom.scale / larger * frame.fitted.width / size.width * editedWidth / edited.fitted.width
        return edited.clamp(Zoom(scale.toFloat(), spot.left.toFloat(), spot.top.toFloat()))
    }

    /** How wide the edited picture is in pixels of this. */
    private val editedWidth: Double get() = edit.crop.width * size.turned(edit.quarterTurns).width
}

/** A photo of this [size] as an edit shows it [to] be, and the one it is [from] in the picture that otherwise shows. */
internal data class OtherEdit(
    val size: PhotoSize,
    val from: PhotoEdit,
    val to: PhotoEdit,
) : Instead {
    override val aspect: Float get() = to.sizeOf(size).run { width / height.toFloat() }

    override fun zoomFrom(
        edited: Frame,
        zoom: Zoom,
    ): Zoom = Original(size, to).zoomTo(edited.copy(aspect = aspect), Original(size, from).zoomFrom(edited, zoom))

    override fun zoomTo(
        edited: Frame,
        zoom: Zoom,
    ): Zoom = Original(size, from).zoomTo(edited, Original(size, to).zoomFrom(edited.copy(aspect = aspect), zoom))
}
