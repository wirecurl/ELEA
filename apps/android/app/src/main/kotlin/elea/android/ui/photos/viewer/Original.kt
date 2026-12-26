package elea.android.ui.photos.viewer

import elea.core.Area
import elea.core.PhotoEdit
import elea.core.PhotoSize

/** A photo as it was taken, and the [edit] in the picture that otherwise shows of it. */
internal data class Original(
    val size: PhotoSize,
    val edit: PhotoEdit,
) {
    val aspect: Float get() = size.width / size.height.toFloat()

    /**
     * What shows of this, in the room of the [edited] picture, the part that [zoom] shows of that: at the same spot, as
     * large. A picture that fits stays so.
     */
    fun zoomFrom(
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

    /** The way back from [zoomFrom]. */
    fun zoomTo(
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
