package elea.android.ui.photos.viewer

import androidx.activity.BackEventCompat
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size

/** How a photo that is pulled away from its place moves on the way to closing the viewer. */
internal data class Pull(
    val offset: Offset = Offset.Zero,
    /** From 0 to 1, how close it is to being gone: the photo shrinks, and what is behind the viewer shows. */
    val share: Float = 0f,
) {
    /** Where something at [rect] in a room of this [size] is. */
    fun move(
        rect: Rect,
        size: Size,
    ): Rect {
        val scale = 1 - share * SHRINK
        val middle = Offset(size.width / 2, size.height / 2)
        return Rect((rect.topLeft - middle) * scale + middle + offset, rect.size * scale)
    }

    internal companion object {
        private const val SHRINK = 0.3f

        /** The share of the way a photo follows a finger that moves it up, where it does not go. */
        private const val RESISTANCE = 0.3f

        /** The pull of a gesture back, which only hints at the way the photo will go. */
        fun of(
            back: BackEventCompat,
            width: Float,
        ): Pull {
            val side = if (back.swipeEdge == BackEventCompat.EDGE_LEFT) 1 else -1
            return Pull(Offset(side * back.progress * width / 12, 0f), back.progress / 2)
        }

        /** The pull of a finger that moved by [distance] in a viewer this [height]. */
        fun of(
            distance: Offset,
            height: Float,
        ): Pull {
            val down = if (distance.y < 0) distance.y * RESISTANCE else distance.y
            val share = if (height > 0) (distance.y / (height / 2)).coerceIn(0f, 1f) else 0f
            return Pull(Offset(distance.x, down), share)
        }
    }
}

/** Whether a swipe down of [distance] in a viewer of [height] that ended at [speed] pixels per second closes it. */
internal fun closes(
    distance: Float,
    speed: Float,
    height: Float,
    density: Float,
): Boolean {
    val flick = 400 * density
    // A flick back against it keeps the photo.
    return speed > -flick && (distance > height * 0.15f || (distance > 24 * density && speed > flick))
}

/** How a layer moves and scales, about its top left corner, so that what is at [photo] in it fills [box]. */
internal fun fill(
    photo: Rect,
    box: Rect,
): Pair<Offset, Float> {
    if (photo.isEmpty) return Offset.Zero to 1f
    val scale = maxOf(box.width / photo.width, box.height / photo.height)
    return box.center - photo.center * scale to scale
}
