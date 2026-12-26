package elea.android.ui.photos.viewer

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size

/**
 * What part of a photo is shown: how many times larger than fitting, and which point of the photo, from 0 to 1 across
 * and down, is in the middle.
 */
internal data class Zoom(
    val scale: Float = 1f,
    val x: Float = 0.5f,
    val y: Float = 0.5f,
) {
    val isFit: Boolean get() = scale == 1f
}

/** The room for a photo, in pixels, and the photo's width over its height. */
internal data class Frame(
    val width: Float,
    val height: Float,
    val aspect: Float,
) {
    /** The photo's size when it fits. */
    val fitted: Size =
        when {
            width <= 0 || height <= 0 || !(aspect > 0) -> Size.Zero
            width / height > aspect -> Size(height * aspect, height)
            else -> Size(width, width / aspect)
        }

    /** Where the photo is when shown as [zoom] says. */
    fun place(zoom: Zoom): Rect {
        val size = fitted * zoom.scale
        return Rect(Offset(width / 2 - zoom.x * size.width, height / 2 - zoom.y * size.height), size)
    }

    /** What shows the photo at [rect], the opposite of [place]. */
    fun zoomOf(rect: Rect): Zoom {
        if (fitted.isEmpty() || rect.isEmpty) return Zoom()
        val x = (width / 2 - rect.left) / rect.width
        val y = (height / 2 - rect.top) / rect.height
        return clamp(Zoom(rect.width / fitted.width, x, y))
    }

    /** Keeps the scale in its limits, and the photo's edges outside the room once it is larger. */
    fun clamp(zoom: Zoom): Zoom {
        val scale = zoom.scale.coerceIn(1f, MAX_SCALE)
        return Zoom(scale, inside(zoom.x, fitted.width * scale, width), inside(zoom.y, fitted.height * scale, height))
    }

    private fun inside(
        middle: Float,
        shown: Float,
        room: Float,
    ): Float {
        if (shown <= room) return 0.5f
        val half = room / shown / 2
        return middle.coerceIn(half, 1 - half)
    }

    /** Makes the photo [factor] times as large, with what is under [point] staying there. */
    fun zoomAt(
        zoom: Zoom,
        factor: Float,
        point: Offset,
    ): Zoom {
        if (fitted.isEmpty() || !(factor > 0)) return zoom
        val scale = (zoom.scale * factor).coerceIn(1f, MAX_SCALE)
        val across = (point.x - width / 2) / fitted.width
        val down = (point.y - height / 2) / fitted.height
        return clamp(
            Zoom(
                scale,
                zoom.x + across / zoom.scale - across / scale,
                zoom.y + down / zoom.scale - down / scale,
            ),
        )
    }

    /** Moves the photo by [distance]. */
    fun pan(
        zoom: Zoom,
        distance: Offset,
    ): Zoom {
        if (fitted.isEmpty()) return zoom
        val size = fitted * zoom.scale
        return clamp(zoom.copy(x = zoom.x - distance.x / size.width, y = zoom.y - distance.y / size.height))
    }

    /** In to what is under [point], [factor] times as large, or back out when the photo is enlarged already. */
    fun toggle(
        zoom: Zoom,
        point: Offset,
        factor: Float = CLOSE_UP,
    ): Zoom = if (zoom.isFit) zoomAt(zoom, factor, point) else Zoom()

    internal companion object {
        /** Enough to show each pixel of a large photo as a few. */
        const val MAX_SCALE = 32f
        const val CLOSE_UP = 2.5f
    }
}
