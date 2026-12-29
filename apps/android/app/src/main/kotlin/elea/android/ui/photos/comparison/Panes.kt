package elea.android.ui.photos.comparison

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import elea.android.ui.photos.edit.Cut
import elea.android.ui.photos.edit.ENLARGED
import elea.android.ui.photos.edit.everyAt
import elea.android.ui.photos.edit.isBeyond
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.Zoom
import elea.core.Arrangement
import elea.core.PhotoSize

/** The panes for photos of these [aspects] in a room of so many pixels, [gap] apart and all of it in the middle. */
internal fun panesIn(
    width: Int,
    height: Int,
    aspects: List<Float>,
    gap: Int,
): List<Rect> {
    if (aspects.isEmpty()) return emptyList()
    val pane = Arrangement.of(width, height, aspects, gap)
    val rows = aspects.indices.chunked(pane.columns)

    fun begin(
        room: Int,
        length: Int,
        count: Int,
    ) = (room - length * count - gap * (count - 1)) / 2
    val top = begin(height, pane.height, rows.size)
    return rows.flatMapIndexed { row, indices ->
        val left = begin(width, pane.width, indices.size)
        indices.indices.map { column ->
            val corner = Offset(left + column * (pane.width + gap).toFloat(), top + row * (pane.height + gap).toFloat())
            Rect(corner, Size(pane.width.toFloat(), pane.height.toFloat()))
        }
    }
}

/** Where a photo is in its pane when all are enlarged by [zoom], which one of another shape follows as far as it goes. */
internal fun Frame.placeIn(zoom: Zoom): Rect = place(clamp(zoom))

/** Whether the photo has more pixels on the screen than its preview, which is so many of them [wide]. */
internal fun Frame.outgrows(
    zoom: Zoom,
    wide: Int,
): Boolean = placeIn(zoom).width > wide * ENLARGED

/** What the pane shows of a photo of this [size]; null while its preview, so many pixels [wide], will do. */
internal fun Frame.cutOf(
    zoom: Zoom,
    size: PhotoSize,
    wide: Int,
): Cut? {
    val place = placeIn(zoom)
    val scale = place.width / size.width
    if (!size.isBeyond(wide, scale)) return null
    val seen = place.intersect(Rect(0f, 0f, width, height))
    if (seen.isEmpty) return null
    val corner = seen.topLeft - place.topLeft
    val area =
        Rect(
            corner.x / place.width,
            corner.y / place.height,
            (corner.x + seen.width) / place.width,
            (corner.y + seen.height) / place.height,
        )
    return Cut(area, everyAt(scale))
}
