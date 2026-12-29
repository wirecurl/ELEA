package elea.android.ui.photos.comparison

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.Zoom
import elea.core.Arrangement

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
