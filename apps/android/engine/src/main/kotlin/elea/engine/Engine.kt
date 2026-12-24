package elea.engine

/** What the numbers of a picture mean. */
public enum class Space { SRGB, DISPLAY_P3 }

/** Some rows of a photo that is [width] by [height] pixels, from the row [first] on. */
public data class Rows(
    val first: Int,
    val count: Int,
    val width: Int,
    val height: Int,
)

/**
 * Where a photo is how bright, for evening out its light. It is told all of the photo with [add], and then only used.
 */
public class LightMap(
    width: Int,
    height: Int,
    space: Space,
) : AutoCloseable {
    internal val number = Native.light(width, height, space.isDisplayP3)

    /** The next [rows] of the photo, from its top to its bottom: [pixels] in RGBA with 8 bits each. */
    public fun add(
        pixels: ByteArray,
        rows: Rows,
    ): Unit = Native.survey(number, pixels, rows.first, rows.count, rows.width, rows.height)

    override fun close(): Unit = Native.closeLight(number)
}

/** Light and colour, ready to be drawn by the same code as on the server. */
public class Development private constructor(
    private val number: Long,
) : AutoCloseable {
    /** Gives [rows] of the photo its light and colour: [pixels] in RGBA with 8 bits each, changed in place. */
    public fun draw(
        pixels: ByteArray,
        rows: Rows,
    ): Unit = Native.develop(number, pixels, rows.first, rows.count, rows.width, rows.height)

    override fun close(): Unit = Native.closeDevelopment(number)

    public companion object {
        /** As exact as the server draws. */
        private const val FINE = 65

        /** Whether [adjustments] even out light, which needs a [LightMap]. */
        public fun evensLight(adjustments: String): Boolean = Native.evens(adjustments)

        /**
         * What [adjustments], in the JSON of the server, do to a photo in this [space]. Null with a look or a form of them
         * the app does not know. Takes a while.
         */
        public fun of(
            adjustments: String,
            space: Space,
            light: LightMap?,
        ): Development? =
            Native
                .development(adjustments, space.isDisplayP3, FINE, light?.number ?: 0)
                .takeIf { it != 0L }
                ?.let(::Development)
    }
}

private val Space.isDisplayP3 get() = this == Space.DISPLAY_P3

/** `crates/android`. Whatever fails there arrives as a [RuntimeException]. */
internal object Native {
    init {
        System.loadLibrary("elea_android")
    }

    @JvmStatic
    external fun light(
        width: Int,
        height: Int,
        isDisplayP3: Boolean,
    ): Long

    @JvmStatic
    external fun survey(
        light: Long,
        pixels: ByteArray,
        row: Int,
        rows: Int,
        width: Int,
        height: Int,
    )

    @JvmStatic
    external fun closeLight(light: Long)

    @JvmStatic
    external fun evens(adjustments: String): Boolean

    @JvmStatic
    external fun development(
        adjustments: String,
        isDisplayP3: Boolean,
        size: Int,
        light: Long,
    ): Long

    @JvmStatic
    external fun develop(
        development: Long,
        pixels: ByteArray,
        row: Int,
        rows: Int,
        width: Int,
        height: Int,
    )

    @JvmStatic
    external fun closeDevelopment(development: Long)
}
