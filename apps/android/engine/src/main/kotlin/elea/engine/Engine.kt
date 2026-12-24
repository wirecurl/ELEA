package elea.engine

/** What the numbers of a picture mean. */
public enum class Space { SRGB, DISPLAY_P3 }

/** Light and colour, computed by the same code as on the server. */
public object Engine {
    /**
     * Gives all [pixels] of a photo, RGBA with 8 bits each, the light and colour that [adjustments] describe in the JSON of
     * the server. False with a look or a form of them the app does not know, which leaves the pixels as they are. Takes a
     * while.
     */
    public fun develop(
        pixels: ByteArray,
        width: Int,
        height: Int,
        space: Space,
        adjustments: String,
    ): Boolean = Native.develop(pixels, width, height, space == Space.DISPLAY_P3, adjustments)
}

/** `crates/android`. Whatever fails there arrives as a [RuntimeException]. */
internal object Native {
    init {
        System.loadLibrary("elea_android")
    }

    @JvmStatic
    external fun develop(
        pixels: ByteArray,
        width: Int,
        height: Int,
        isDisplayP3: Boolean,
        adjustments: String,
    ): Boolean
}
