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

/** Numbers for a graphics card: rows of [width] texels, four halves each. */
public class Texture internal constructor(
    public val width: Int,
    public val texels: ByteArray,
) {
    public val height: Int get() = texels.size / (width * TEXEL)

    private companion object {
        const val TEXEL = 8
    }
}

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

    /** The map itself, once it was told all of the photo. */
    public fun texture(): Texture = Texture(Native.mapWidth(number), Native.map(number))

    override fun close(): Unit = Native.closeLight(number)
}

/** How many samples the table of a [Development] has along each side. More are closer to the settings and take longer. */
public enum class Detail(
    public val size: Int,
) {
    /** For drawing with this code while a finger moves. */
    QUICK(17),

    /** For a screen. */
    LIVE(33),

    /** As the server draws. */
    FINE(65),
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

    /** The table, for drawing on a graphics card: 257 places along a side, then the colours, red first and blue last. */
    public fun texture(): Texture = Texture(TABLE_WIDTH, Native.table(number, TABLE_WIDTH))

    override fun close(): Unit = Native.closeDevelopment(number)

    public companion object {
        private const val TABLE_WIDTH = 256

        /** Whether [adjustments] even out light, which needs a [LightMap]. */
        public fun evensLight(adjustments: String): Boolean = Native.evens(adjustments)

        /** Whether the app knows the look in [adjustments]. To draw an imported one it needs its [LookTable] too. */
        public fun knows(adjustments: String): Boolean = Native.knows(adjustments)

        /**
         * What [adjustments], in the JSON of the server, do to a photo in this [space]. Null with a look or a form of them
         * the app does not know, and without the [table] their look needs. Takes a while.
         */
        public fun of(
            adjustments: String,
            space: Space,
            light: LightMap?,
            table: LookTable? = null,
            detail: Detail = Detail.FINE,
        ): Development? =
            Native
                .development(adjustments, space.isDisplayP3, detail.size, light?.number ?: 0, table?.number ?: 0)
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
    external fun mapWidth(light: Long): Int

    @JvmStatic
    external fun map(light: Long): ByteArray

    @JvmStatic
    external fun closeLight(light: Long)

    @JvmStatic
    external fun evens(adjustments: String): Boolean

    @JvmStatic
    external fun knows(adjustments: String): Boolean

    @JvmStatic
    external fun development(
        adjustments: String,
        isDisplayP3: Boolean,
        size: Int,
        light: Long,
        table: Long,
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
    external fun table(
        development: Long,
        width: Int,
    ): ByteArray

    @JvmStatic
    external fun closeDevelopment(development: Long)

    @JvmStatic
    external fun colour(colour: String): String

    @JvmStatic
    external fun adjustments(colour: String): String

    @JvmStatic
    external fun amounts(colour: String): DoubleArray

    @JvmStatic
    external fun withAmount(
        colour: String,
        setting: Int,
        value: Double,
    ): String

    @JvmStatic
    external fun own(colour: String): String

    @JvmStatic
    external fun style(colour: String): String?

    @JvmStatic
    external fun withStyle(
        colour: String,
        style: String?,
        strength: Double,
    ): String

    @JvmStatic
    external fun withStrength(
        colour: String,
        strength: Double,
    ): String

    @JvmStatic
    external fun laidExactly(colour: String): String

    @JvmStatic
    external fun lookTable(
        name: String,
        bytes: ByteArray,
    ): Long

    @JvmStatic
    external fun closeLookTable(table: Long)

    @JvmStatic
    external fun tableName(adjustments: String): String?

    @JvmStatic
    external fun curve(
        colour: String,
        channel: Int,
    ): DoubleArray

    @JvmStatic
    external fun curveLine(
        colour: String,
        channel: Int,
    ): DoubleArray

    @JvmStatic
    external fun withPointMoved(
        colour: String,
        channel: Int,
        index: Int,
        x: Double,
        y: Double,
    ): String

    @JvmStatic
    external fun withPoint(
        colour: String,
        channel: Int,
        x: Double,
        y: Double,
    ): String?

    @JvmStatic
    external fun withCurveSplit(
        colour: String,
        channel: Int,
    ): String?

    @JvmStatic
    external fun withoutPoint(
        colour: String,
        channel: Int,
        index: Int,
    ): String

    @JvmStatic
    external fun has(
        colour: String,
        section: Int,
    ): Boolean

    @JvmStatic
    external fun without(
        colour: String,
        section: Int,
    ): String

    @JvmStatic
    external fun withoutLook(colour: String): String

    @JvmStatic
    external fun withoutExposure(adjustments: String): String

    @JvmStatic
    external fun presets(presets: String): Long

    @JvmStatic
    external fun closePresets(presets: Long)

    @JvmStatic
    external fun offers(presets: Long): String

    @JvmStatic
    external fun laidOffer(
        presets: Long,
        colour: String,
    ): String?

    @JvmStatic
    external fun foundStyle(colour: String): String?

    @JvmStatic
    external fun tableForStyle(
        colour: String,
        style: String,
    ): String?

    @JvmStatic
    external fun withStyleOfAnother(
        colour: String,
        style: String,
        geometry: String?,
        width: Int,
        height: Int,
        thumbnail: ByteArray?,
        thumbnailWidth: Int,
        thumbnailHeight: Int,
        table: Long,
    ): String?

    @JvmStatic
    external fun subject(
        photo: ByteArray,
        width: Int,
        height: Int,
        thumbnail: ByteArray,
        thumbnailWidth: Int,
        thumbnailHeight: Int,
    ): Long

    @JvmStatic
    external fun closeSubject(subject: Long)

    @JvmStatic
    external fun sitting(
        subject: Long,
        own: String,
        geometry: String,
        width: Int,
        height: Int,
        side: Int,
    ): Long

    @JvmStatic
    external fun closeSitting(sitting: Long)

    @JvmStatic
    external fun fitting(
        sitting: Long,
        presets: Long,
        id: String,
        table: Long,
    ): String?

    @JvmStatic
    external fun tile(
        sitting: Long,
        style: String?,
        table: Long,
    ): ByteArray

    @JvmStatic
    external fun words(
        stages: String,
        width: Int,
        height: Int,
    ): String

    @JvmStatic
    external fun steps(
        stages: String,
        at: Int,
    ): String

    @JvmStatic
    external fun history(
        history: String,
        width: Int,
        height: Int,
    ): Long

    @JvmStatic
    external fun closeHistory(history: Long)

    @JvmStatic
    external fun versions(history: Long): String

    @JvmStatic
    external fun stage(
        history: Long,
        version: Int,
        step: Int,
    ): String

    @JvmStatic
    external fun isSameStage(
        one: String,
        other: String,
    ): Boolean

    @JvmStatic
    external fun stageTile(
        subject: Long,
        stage: String,
        side: Int,
        table: Long,
    ): ByteArray
}
