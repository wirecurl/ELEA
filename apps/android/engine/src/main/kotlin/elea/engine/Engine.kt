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

    /** With [others] of the same width below it. */
    public fun over(others: List<Texture>): Texture {
        require(others.all { it.width == width }) { "they lie below each other" }
        return Texture(width, others.fold(texels) { all, other -> all + other.texels })
    }

    private companion object {
        const val TEXEL = 8
    }
}

/** What a photo has where. It is told all of the photo with [add], and then only used. */
public sealed interface PhotoMap : AutoCloseable {
    /** The next [rows] of the photo, from its top to its bottom: [pixels] in RGBA with 8 bits each. */
    public fun add(
        pixels: ByteArray,
        rows: Rows,
    )
}

/** Where a photo is how bright, for evening out its light. */
public class LightMap(
    width: Int,
    height: Int,
    space: Space,
) : PhotoMap {
    internal val number = Native.light(width, height, space.isDisplayP3)

    override fun add(
        pixels: ByteArray,
        rows: Rows,
    ): Unit = Native.survey(number, pixels, rows.first, rows.count, rows.width, rows.height)

    /** The map itself, once it was told all of the photo. */
    public fun texture(): Texture = Texture(Native.mapWidth(number), Native.map(number))

    override fun close(): Unit = Native.closeLight(number)
}

/** What a photo has where for its texture, its clarity and its haze. */
public class DetailMap(
    width: Int,
    height: Int,
    space: Space,
) : PhotoMap {
    internal val number = Native.detail(width, height, space.isDisplayP3)

    override fun add(
        pixels: ByteArray,
        rows: Rows,
    ): Unit = Native.surveyDetail(number, pixels, rows.first, rows.count, rows.width, rows.height)

    /**
     * Four numbers for the area around each cell, once it was told all of the photo: the light there is that of the pixel
     * times the first plus the second, its haze that light times the third plus the fourth.
     */
    public fun areas(): Texture = Texture(Native.areasWidth(number), Native.areas(number))

    /** The finer map in red and green: 127 steps of texture around 128, and how much is skin. */
    public fun fine(): Pixels {
        val (width, bytes) = Native.fineWidth(number) to Native.fine(number)
        return Pixels(width, bytes.size / (width * Int.SIZE_BYTES), bytes)
    }

    /** The light in the haze, red, green and blue, and how many stops the photo gets darker without it. */
    public fun haze(): FloatArray = Native.haze(number)

    override fun close(): Unit = Native.closeDetail(number)
}

/** The vignette of a picture that the crop has left of a photo. */
public class Vignette private constructor(
    private val number: Long,
) : AutoCloseable {
    /** Draws it on [rows] of the picture: [pixels] in RGBA with 8 bits each, changed in place. */
    public fun draw(
        pixels: ByteArray,
        rows: Rows,
    ): Unit = Native.drawVignette(number, pixels, rows.first, rows.count, rows.width, rows.height)

    /** How much of each pixel it takes, in 255 steps, for laying black over the picture, or white for a bright one. */
    public fun veil(): ByteArray = Native.veil(number)

    override fun close(): Unit = Native.closeVignette(number)

    public companion object {
        /** The one in [adjustments], in the JSON of the server, for a picture of this size; null without one. */
        public fun of(
            adjustments: String,
            width: Int,
            height: Int,
        ): Vignette? = Native.vignette(adjustments, width, height).takeIf { it != 0L }?.let(::Vignette)
    }
}

/** The grain of a picture that the crop has left of a photo, which comes last. */
public class Grain private constructor(
    private val number: Long,
    private val width: Int,
    private val amount: Double,
) : AutoCloseable {
    /**
     * Lays it over [rows] of the picture, [amount] percent strong: [pixels] in RGBA with 8 bits each, changed in place.
     */
    public fun draw(
        pixels: ByteArray,
        rows: Rows,
        amount: Double = this.amount,
    ): Unit = Native.drawGrain(number, amount, pixels, rows.first, rows.count, rows.width, rows.height)

    /**
     * How far all of it moves a middle grey at each pixel, for a graphics card: red and green are the high and the low
     * byte of a number of 256th parts of a step of 255, and 32768 is not at all.
     */
    public fun texels(): Pixels {
        val bytes = Native.grainTexels(number)
        return Pixels(width, bytes.size / (width * Int.SIZE_BYTES), bytes)
    }

    override fun close(): Unit = Native.closeGrain(number)

    public companion object {
        /** The one in [adjustments], in the JSON of the server, for a picture of this size; null without any. */
        public fun of(
            adjustments: String,
            width: Int,
            height: Int,
        ): Grain? =
            Native.grain(adjustments, width, height).takeIf { it != 0L }?.let {
                Grain(it, width, Colour.of("""{"adjustments":$adjustments}""")[Setting.GRAIN])
            }
    }
}

/** How many samples the table of a [Development] has along each side. More are closer to the settings and take longer. */
public enum class Fineness(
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
    /** Whether it takes the light behind the photo to draw it. */
    public val isLit: Boolean,
) : AutoCloseable {
    /**
     * Gives [rows] of the photo its light and colour: [pixels] in RGBA with 8 bits each, changed in place. One that
     * [is lit][isLit] needs the [light] behind each of them, in the codes of the server and RGBA as well.
     */
    public fun draw(
        pixels: ByteArray,
        rows: Rows,
        light: ByteArray? = null,
    ): Unit = Native.develop(number, pixels, light, rows.first, rows.count, rows.width, rows.height)

    /** As the other one, for this [part] of a photo that is [width] by [height] pixels. */
    public fun draw(
        pixels: ByteArray,
        part: Part,
        width: Int,
        height: Int,
        light: ByteArray? = null,
    ) {
        val (left, top, right, bottom) = part
        Native.developPart(number, pixels, light, width, height, left, top, right, bottom)
    }

    /**
     * The table, for drawing on a graphics card: 257 places along a side, then the colours, red first and blue last. That
     * of the photo comes first, and then those of the masks that change something.
     */
    public fun texture(index: Int = 0): Texture = Texture(TABLE_WIDTH, Native.table(number, index, TABLE_WIDTH))

    /**
     * What linear light is multiplied by before the table with the same [index] is asked, in a texture as that one, by the
     * code of the light behind the pixel; null where that changes nothing.
     */
    public fun relight(index: Int = 0): Texture? =
        Native.relightTable(number, index, TABLE_WIDTH)?.let { Texture(TABLE_WIDTH, it) }

    override fun close(): Unit = Native.closeDevelopment(number)

    public companion object {
        private const val TABLE_WIDTH = 256

        /** Whether [adjustments] even out light, which needs a [LightMap]. */
        public fun needsLight(adjustments: String): Boolean = Native.needsLight(adjustments)

        /** Whether [adjustments] change texture, clarity or haze, which needs a [DetailMap]. */
        public fun needsDetail(adjustments: String): Boolean = Native.needsDetail(adjustments)

        /** Whether the app knows the look in [adjustments]. To draw an imported one it needs its [LookTable] too. */
        public fun knows(adjustments: String): Boolean = Native.knows(adjustments)

        /**
         * What [adjustments], in the JSON of the server, do to a photo in this [space], but for a [Vignette], [Grain]
         * and what a map is missing for. Null with a look or a form of them the app does not know, and without the
         * [table] their look needs. With the [masks] of the photo it is for that alone. What starts from the light is drawn
         * on that with the [sensor] of the photo, else on the picture as close as that comes. Takes a while.
         */
        public fun of(
            adjustments: String,
            space: Space,
            light: LightMap?,
            detail: DetailMap?,
            table: LookTable? = null,
            fineness: Fineness = Fineness.FINE,
            masks: PhotoMasks? = null,
            base: Base = Base.PICTURE,
            sensor: Sensor? = null,
        ): Development? =
            Native
                .development(
                    adjustments,
                    space.isDisplayP3,
                    fineness.size,
                    base.isLight,
                    sensor?.number ?: 0,
                    light?.number ?: 0,
                    detail?.number ?: 0,
                    table?.number ?: 0,
                    masks?.let { FORMAT.encodeToString(it.masks) },
                    masks?.places?.number ?: 0,
                    masks?.brightness?.number ?: 0,
                    masks?.tints?.number ?: 0,
                ).takeIf { it != 0L }
                ?.let { Development(it, isLit = base.isLight && sensor != null) }
    }
}

internal val Space.isDisplayP3 get() = this == Space.DISPLAY_P3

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
    external fun detail(
        width: Int,
        height: Int,
        isDisplayP3: Boolean,
    ): Long

    @JvmStatic
    external fun surveyDetail(
        detail: Long,
        pixels: ByteArray,
        row: Int,
        rows: Int,
        width: Int,
        height: Int,
    )

    @JvmStatic
    external fun areasWidth(detail: Long): Int

    @JvmStatic
    external fun areas(detail: Long): ByteArray

    @JvmStatic
    external fun fineWidth(detail: Long): Int

    @JvmStatic
    external fun fine(detail: Long): ByteArray

    @JvmStatic
    external fun haze(detail: Long): FloatArray

    @JvmStatic
    external fun closeDetail(detail: Long)

    @JvmStatic
    external fun needsLight(adjustments: String): Boolean

    @JvmStatic
    external fun needsDetail(adjustments: String): Boolean

    @JvmStatic
    external fun knows(adjustments: String): Boolean

    @JvmStatic
    external fun development(
        adjustments: String,
        isDisplayP3: Boolean,
        size: Int,
        isFromLight: Boolean,
        sensor: Long,
        light: Long,
        detail: Long,
        table: Long,
        masks: String?,
        places: Long,
        brightness: Long,
        tints: Long,
    ): Long

    @JvmStatic
    external fun develop(
        development: Long,
        pixels: ByteArray,
        light: ByteArray?,
        row: Int,
        rows: Int,
        width: Int,
        height: Int,
    )

    @JvmStatic
    external fun developPart(
        development: Long,
        pixels: ByteArray,
        light: ByteArray?,
        width: Int,
        height: Int,
        left: Int,
        top: Int,
        right: Int,
        bottom: Int,
    )

    @JvmStatic
    external fun table(
        development: Long,
        index: Int,
        width: Int,
    ): ByteArray

    @JvmStatic
    external fun relightTable(
        development: Long,
        index: Int,
        width: Int,
    ): ByteArray?

    @JvmStatic
    external fun sensor(rendering: String): Long

    @JvmStatic
    external fun closeSensor(sensor: Long)

    @JvmStatic
    external fun closeDevelopment(development: Long)

    @JvmStatic
    external fun vignette(
        adjustments: String,
        width: Int,
        height: Int,
    ): Long

    @JvmStatic
    external fun drawVignette(
        vignette: Long,
        pixels: ByteArray,
        row: Int,
        rows: Int,
        width: Int,
        height: Int,
    )

    @JvmStatic
    external fun veil(vignette: Long): ByteArray

    @JvmStatic
    external fun closeVignette(vignette: Long)

    @JvmStatic
    external fun grain(
        adjustments: String,
        width: Int,
        height: Int,
    ): Long

    @JvmStatic
    external fun drawGrain(
        grain: Long,
        amount: Double,
        pixels: ByteArray,
        row: Int,
        rows: Int,
        width: Int,
        height: Int,
    )

    @JvmStatic
    external fun grainTexels(grain: Long): ByteArray

    @JvmStatic
    external fun closeGrain(grain: Long)

    @JvmStatic
    external fun colour(colour: String): String

    @JvmStatic
    external fun isAllKnown(colour: String): Boolean

    @JvmStatic
    external fun adjustments(colour: String): String

    @JvmStatic
    external fun amounts(colour: String): DoubleArray

    @JvmStatic
    external fun exposing(
        colour: String,
        masks: String,
        editing: Int,
    ): String

    @JvmStatic
    external fun settled(
        colour: String,
        masks: String,
        before: String,
    ): String

    @JvmStatic
    external fun isFromLight(colour: String): Boolean

    @JvmStatic
    external fun startingFrom(
        colour: String,
        isFromLight: Boolean,
    ): String

    @JvmStatic
    external fun asksForLight(
        colour: String,
        masks: String,
    ): Boolean

    @JvmStatic
    external fun carried(
        colour: String,
        masks: String,
        isFromLight: Boolean,
    ): String

    @JvmStatic
    external fun copied(
        colour: String,
        had: String,
        masks: String,
        hasLight: Boolean,
    ): String

    @JvmStatic
    external fun withAmount(
        colour: String,
        setting: Int,
        value: Double,
        exposing: String,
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
    external fun developing(colour: String): String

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
        exposing: String,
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
    external fun learnSubject(
        subject: Long,
        name: String,
        cells: ByteArray,
        across: Int,
        down: Int,
    ): Boolean

    @JvmStatic
    external fun closeSubject(subject: Long)

    @JvmStatic
    external fun sitting(
        subject: Long,
        own: String,
        exposing: String,
        geometry: String,
        retouch: String,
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
    external fun isSameState(
        one: String,
        other: String,
    ): Boolean

    @JvmStatic
    external fun unknownOf(state: String): String?

    @JvmStatic
    external fun stageTile(
        subject: Long,
        stage: String,
        side: Int,
        table: Long,
    ): ByteArray

    @JvmStatic
    external fun brightness(
        width: Int,
        height: Int,
        isDisplayP3: Boolean,
    ): Long

    @JvmStatic
    external fun surveyBrightness(
        brightness: Long,
        pixels: ByteArray,
        row: Int,
        rows: Int,
        width: Int,
        height: Int,
    )

    @JvmStatic
    external fun brightnessWidth(brightness: Long): Int

    @JvmStatic
    external fun brightnessMap(brightness: Long): ByteArray

    @JvmStatic
    external fun closeBrightness(brightness: Long)

    @JvmStatic
    external fun tints(
        width: Int,
        height: Int,
        isDisplayP3: Boolean,
    ): Long

    @JvmStatic
    external fun surveyTints(
        tints: Long,
        pixels: ByteArray,
        row: Int,
        rows: Int,
        width: Int,
        height: Int,
    )

    @JvmStatic
    external fun tintWidth(tints: Long): Int

    @JvmStatic
    external fun tintMap(tints: Long): ByteArray

    @JvmStatic
    external fun closeTints(tints: Long)

    @JvmStatic
    external fun tintRows(
        red: Double,
        yellow: Double,
        tolerance: Double,
    ): FloatArray

    @JvmStatic
    external fun swatch(
        red: Double,
        yellow: Double,
    ): Int

    @JvmStatic
    external fun subjectEdges(
        cells: ByteArray,
        across: Int,
        down: Int,
        width: Int,
        height: Int,
    ): Long

    @JvmStatic
    external fun surveySubjectEdges(
        edges: Long,
        pixels: ByteArray,
        row: Int,
        rows: Int,
        width: Int,
        height: Int,
    )

    @JvmStatic
    external fun subjectEdgesWidth(edges: Long): Int

    @JvmStatic
    external fun subjectEdgesMap(edges: Long): ByteArray

    @JvmStatic
    external fun closeSubjectEdges(edges: Long)

    @JvmStatic
    external fun newMask(
        isCircle: Boolean,
        geometry: String,
        width: Int,
        height: Int,
    ): String

    @JvmStatic
    external fun draggedMask(
        mask: String,
        grip: Int,
        x: Double,
        y: Double,
    ): String

    @JvmStatic
    external fun turnedMask(
        mask: String,
        degrees: Double,
    ): String

    @JvmStatic
    external fun maskOutline(
        mask: String,
        geometry: String,
        width: Int,
        height: Int,
        reach: Double,
    ): DoubleArray

    @JvmStatic
    external fun maskEdge(
        mask: String,
        x: Double,
        y: Double,
    ): DoubleArray

    @JvmStatic
    external fun brushRadius(
        size: Double,
        long: Double,
    ): Double

    @JvmStatic
    external fun strokeRoom(
        masks: String,
        index: Int,
        shape: Int,
    ): Int

    @JvmStatic
    external fun strokeAlong(
        path: DoubleArray,
        radius: Double,
        softness: Double,
        erases: Boolean,
        most: Int,
    ): String?

    @JvmStatic
    external fun maskPlaces(
        width: Int,
        height: Int,
    ): Long

    @JvmStatic
    external fun learnEdges(
        places: Long,
        name: String,
        edges: Long,
    )

    @JvmStatic
    external fun forgetEdges(
        places: Long,
        name: String,
    )

    @JvmStatic
    external fun closeMaskPlaces(places: Long)

    @JvmStatic
    external fun coverageWidth(places: Long): Int

    @JvmStatic
    external fun coverage(
        places: Long,
        mask: String,
    ): ByteArray

    @JvmStatic
    external fun maskArea(
        places: Long,
        mask: String,
        shape: Int,
        stroke: String?,
        brightness: Long,
        tints: Long,
    ): ByteArray

    @JvmStatic
    external fun codeText(code: String): String

    @JvmStatic
    external fun level(
        pixels: ByteArray,
        width: Int,
        height: Int,
        mirrored: Boolean,
        quarterTurns: Int,
    ): DoubleArray

    @JvmStatic
    external fun patch(
        x: Double,
        y: Double,
        width: Int,
        height: Int,
    ): IntArray

    @JvmStatic
    external fun white(
        pixels: ByteArray,
        width: Int,
        height: Int,
        isDisplayP3: Boolean,
        isFromLight: Boolean,
    ): DoubleArray

    @JvmStatic
    external fun tint(
        pixels: ByteArray,
        width: Int,
        height: Int,
        isDisplayP3: Boolean,
    ): DoubleArray

    @JvmStatic
    external fun aim(
        pixels: ByteArray,
        width: Int,
        height: Int,
        isDisplayP3: Boolean,
        colour: String,
    ): DoubleArray

    @JvmStatic
    external fun retouching(
        retouch: String,
        before: String?,
        width: Int,
        height: Int,
        left: Int,
        top: Int,
        right: Int,
        bottom: Int,
    ): Long

    @JvmStatic
    external fun retouchingNeeds(retouching: Long): IntArray

    @JvmStatic
    external fun retouchingAreas(retouching: Long): IntArray

    @JvmStatic
    external fun tellRetouching(
        retouching: Long,
        pixels: ByteArray,
        left: Int,
        top: Int,
        right: Int,
        bottom: Int,
    )

    @JvmStatic
    external fun retouch(retouching: Long): IntArray

    @JvmStatic
    external fun retouched(
        retouching: Long,
        index: Int,
    ): ByteArray

    @JvmStatic
    external fun closeRetouching(retouching: Long)

    @JvmStatic
    external fun refining(
        adjustments: String,
        scale: Double,
    ): Long

    @JvmStatic
    external fun refiningNeeds(
        refining: Long,
        width: Int,
        height: Int,
        left: Int,
        top: Int,
        right: Int,
        bottom: Int,
    ): IntArray

    @JvmStatic
    external fun refine(
        refining: Long,
        pixels: ByteArray,
        width: Int,
        height: Int,
        left: Int,
        top: Int,
        right: Int,
        bottom: Int,
    ): ByteArray

    @JvmStatic
    external fun closeRefining(refining: Long)

    @JvmStatic
    external fun spotRadius(size: Double): Double

    @JvmStatic
    external fun spotSize(radius: Double): Double

    @JvmStatic
    external fun spotMarks(
        spots: String,
        geometry: String,
        width: Int,
        height: Int,
    ): DoubleArray

    @JvmStatic
    external fun areSpots(
        spots: String,
        width: Int,
        height: Int,
    ): Boolean

    @JvmStatic
    external fun areEyes(
        eyes: String,
        width: Int,
        height: Int,
    ): Boolean

    @JvmStatic
    external fun eyeArea(
        across: Double,
        down: Double,
        reach: Double,
        unsure: Int,
        width: Int,
        height: Int,
    ): IntArray

    @JvmStatic
    external fun findEye(
        across: Double,
        down: Double,
        reach: Double,
        unsure: Int,
        pixels: ByteArray,
        left: Int,
        top: Int,
        right: Int,
        bottom: Int,
        width: Int,
        height: Int,
    ): DoubleArray

    @JvmStatic
    external fun strokeOutline(
        points: DoubleArray,
        radius: Double,
    ): String

    @JvmStatic
    external fun spotStroke(
        path: DoubleArray,
        radius: Double,
        spots: String,
        strokes: IntArray,
        width: Int,
        height: Int,
    ): DoubleArray

    @JvmStatic
    external fun movedStroke(
        points: DoubleArray,
        right: Double,
        down: Double,
        width: Int,
        height: Int,
    ): DoubleArray

    @JvmStatic
    external fun withSourceMoved(
        spot: String,
        right: Double,
        down: Double,
        width: Int,
        height: Int,
    ): String?

    @JvmStatic
    external fun finder(
        pixels: ByteArray,
        width: Int,
        height: Int,
        fullWidth: Int,
        fullHeight: Int,
    ): Long

    @JvmStatic
    external fun closeFinder(finder: Long)

    @JvmStatic
    external fun findPatches(
        finder: Long,
        points: DoubleArray,
        radius: Double,
        others: String,
    ): String?

    @JvmStatic
    external fun misfit(
        finder: Long,
        spot: String,
        others: String,
    ): Double

    @JvmStatic
    external fun improvementStarts(
        pixels: ByteArray,
        width: Int,
        height: Int,
        map: ByteArray,
        across: Int,
        down: Int,
        isSky: Boolean,
    ): String?

    @JvmStatic
    external fun improvementsIn(
        masks: String,
        isFromLight: Boolean,
    ): String

    @JvmStatic
    external fun withImprovementOf(
        masks: String,
        subject: String,
        improvement: String?,
        strength: Int,
        isFromLight: Boolean,
    ): String

    @JvmStatic
    external fun draftCrop(draft: DoubleArray): DoubleArray

    @JvmStatic
    external fun nearRatio(draft: DoubleArray): Int

    @JvmStatic
    external fun turnedDraft(
        draft: DoubleArray,
        quarters: Int,
    ): DoubleArray

    @JvmStatic
    external fun mirroredDraft(draft: DoubleArray): DoubleArray

    @JvmStatic
    external fun straightenedDraft(
        draft: DoubleArray,
        degrees: Double,
    ): DoubleArray

    @JvmStatic
    external fun tiltedDraft(
        draft: DoubleArray,
        isVertical: Boolean,
        amount: Double,
    ): DoubleArray

    @JvmStatic
    external fun levelledDraft(
        draft: DoubleArray,
        straighten: Double,
        vertical: Double,
        horizontal: Double,
    ): DoubleArray

    @JvmStatic
    external fun draftWithRatio(
        draft: DoubleArray,
        ratio: Int,
    ): DoubleArray

    @JvmStatic
    external fun draftWithUpright(
        draft: DoubleArray,
        upright: Boolean,
    ): DoubleArray

    @JvmStatic
    external fun draggedDraft(
        draft: DoubleArray,
        across: Int,
        down: Int,
        x: Double,
        y: Double,
    ): DoubleArray

    @JvmStatic
    external fun zoomedDraft(
        draft: DoubleArray,
        factor: Double,
        x: Double,
        y: Double,
    ): DoubleArray
}
