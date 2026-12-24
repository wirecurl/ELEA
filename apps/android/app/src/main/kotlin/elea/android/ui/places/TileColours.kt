package elea.android.ui.places

import androidx.compose.ui.graphics.ColorMatrix

/**
 * The colours of a tile, which keeps 35 % of its own so that the photos on it stand out, and in the dark theme is less
 * bright, as in the web app.
 */
internal fun tileColours(dark: Boolean) =
    ColorMatrix().apply {
        setToSaturation(0.35f)
        if (dark) {
            // Brightness 0.8 and then contrast 1.1 around the middle.
            val scale = 0.8f * 1.1f
            val shift = 255 * (1 - 1.1f) / 2
            for (row in 0 until 3) {
                for (column in 0 until 3) this[row, column] *= scale
                this[row, 4] = shift
            }
        }
    }
