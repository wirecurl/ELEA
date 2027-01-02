package elea.engine

import elea.core.BrushStroke
import elea.core.Mask
import elea.core.MaskKind
import elea.core.Place
import elea.core.TintRange
import elea.core.isAround
import kotlinx.serialization.Serializable

/** What a mask can change, in the order in which it is offered. */
public val MASK_SETTINGS: List<Setting> = Mask.AMOUNTS.map { Setting.valueOf(it.uppercase()) }

/** What holds of a mask by which it is dragged, in the order of `crates/android`. */
public enum class MaskGrip {
    /** All of it, by its middle. */
    WHOLE,

    /** The end of a gradient up to which all of it is. */
    FROM,
    TO,

    /** The left or right side of a circle, and the upper or lower one. */
    WIDTH,
    HEIGHT,

    /** Its edge, which makes it larger in its shape. */
    EDGE,

    /** The top, which turns it. */
    TOP,
}

/** What a mask is called: its kind, and its number among those of that kind in the photo. */
@Serializable
public data class MaskName(
    val kind: MaskKind,
    val number: Int,
)

private val Setting.field get() = name.lowercase()

/** One of the [MASK_SETTINGS]. */
public operator fun Mask.get(setting: Setting): Double = adjustments[setting.field] ?: 0.0

public fun Mask.with(
    setting: Setting,
    value: Double,
): Mask {
    require(setting in MASK_SETTINGS)
    val others = adjustments - setting.field
    return copy(adjustments = if (value == 0.0) others else others + (setting.field to value.coerceIn(setting.range)))
}

public val Mask.changesDetail: Boolean
    get() = listOf(Setting.TEXTURE, Setting.CLARITY, Setting.DEHAZE).any { this[it] != 0.0 }

/** With what it is held by at a [place]. */
public fun Mask.dragged(
    grip: MaskGrip,
    place: Place,
): Mask = shaped(Native.draggedMask(shape, grip.ordinal, place.x, place.y))

/** With its circle turned clockwise. */
public fun Mask.turned(degrees: Double): Mask = shaped(Native.turnedMask(shape, degrees))

/** The place on the edge of its circle on the way from the middle to a [place]. */
public fun Mask.edgeTowards(place: Place): Place =
    Native.maskEdge(shape, place.x, place.y).let { (x, y) -> Place(x, y) }

/** Where its shape is on a photo of [width] by [height] pixels with an edit of this [geometry]; null without one. */
public fun Mask.outline(
    geometry: String,
    width: Int,
    height: Int,
): MaskOutline? {
    if (gradient == null && circle == null) return null
    val reach = (width + height).toDouble()
    val numbers = Native.maskOutline(shape, geometry, width, height, reach)
    return MaskOutline(kind, numbers.places)
}

/** Without its strokes, which are many and no part of how it is dragged. */
private val Mask.shape: String get() = FORMAT.encodeToString(Mask(gradient, circle))

private fun Mask.shaped(text: String): Mask {
    val shape = FORMAT.decodeFromString<Mask>(text)
    return copy(gradient = shape.gradient, circle = shape.circle)
}

private val Mask.text: String get() = FORMAT.encodeToString(this)

/** A gradient or a circle that changes nothing yet, in the middle of what an edit of this [geometry] shows. */
public fun newMask(
    kind: MaskKind,
    geometry: String,
    width: Int,
    height: Int,
): Mask {
    require(kind == MaskKind.GRADIENT || kind == MaskKind.CIRCLE) { "only these lie where the photo is not asked" }
    return FORMAT.decodeFromString(Native.newMask(kind == MaskKind.CIRCLE, geometry, width, height))
}

/** What the mask at this [index] is called. */
public fun List<Mask>.nameOf(index: Int): MaskName {
    val kind = this[index].kind
    return MaskName(kind, take(index + 1).count { it.kind == kind })
}

/** The shape of a mask in the frame of the crop, in pixels of the photo. */
public class MaskOutline internal constructor(
    kind: MaskKind,
    points: List<Place>,
) {
    /** Where the mask is dragged by what. */
    public val grips: List<Pair<MaskGrip, Place>>

    /** The lines of a gradient through its grips in their order, from one end to the other. */
    public val lines: List<Pair<Place, Place>>

    /** The edge of a circle, and within it the one up to which all of it is. */
    public val edges: List<List<Place>>

    init {
        val held = if (kind == MaskKind.CIRCLE) ROUND else STRAIGHT
        grips = held.zip(points)
        val rest = points.drop(held.size)
        lines = if (kind == MaskKind.GRADIENT) rest.chunked(2) { (from, to) -> from to to } else emptyList()
        edges = if (kind == MaskKind.CIRCLE) rest.chunked(rest.size / 2) else emptyList()
    }

    private companion object {
        val STRAIGHT = listOf(MaskGrip.WHOLE, MaskGrip.FROM, MaskGrip.TO)
        val ROUND = listOf(MaskGrip.WHOLE, MaskGrip.WIDTH, MaskGrip.WIDTH, MaskGrip.HEIGHT, MaskGrip.TOP)
    }
}

internal val List<Place>.numbers: DoubleArray
    get() = DoubleArray(size * 2) { this[it / 2].run { if (it % 2 == 0) x else y } }

internal val DoubleArray.places: List<Place> get() = asList().chunked(2) { (x, y) -> Place(x, y) }

/** How a finger paints. */
@Serializable
public data class Brush(
    val size: Double = MIDDLE,
    /** On how many percent of the way to the middle a stroke fades. */
    val softness: Double = MIDDLE,
    val erases: Boolean = false,
) {
    /** Its radius in a photo whose longer side has [long] pixels of the screen, for which a larger brush paints finer. */
    public fun radiusOn(long: Double): Double = Native.brushRadius(size, long)

    /**
     * The one that does to a [shape] of the [mask] what this one is to do to what that stands for, which grows by what is
     * taken from a shape that it is all around.
     */
    public fun on(
        mask: Mask,
        shape: Int,
    ): Brush = copy(erases = erases != mask.isAround(shape))

    /** The stroke along a [path] in at most so many points; null without any. */
    public fun strokeAlong(
        path: List<Place>,
        radius: Double,
        most: Int,
    ): BrushStroke? =
        Native.strokeAlong(path.numbers, radius, softness, erases, most)?.let { FORMAT.decodeFromString(it) }

    public companion object {
        public const val MIDDLE: Double = 50.0
        public val SIZES: ClosedFloatingPointRange<Double> = 1.0..100.0

        /** How many points a further stroke may have in a [shape] of the mask at [index]; either may yet have to begin. */
        public fun roomIn(
            masks: List<Mask>,
            index: Int,
            shape: Int,
        ): Int = Native.strokeRoom(FORMAT.encodeToString(masks), index, shape)
    }
}

/** What each of some cells of a photo has, in rows of [width]. */
public class Cells(
    public val width: Int,
    public val bytes: ByteArray,
) {
    public val height: Int get() = bytes.size / width
}

/** How bright a photo is around each place, for the brightness ranges of its masks. */
public class BrightnessMap(
    width: Int,
    height: Int,
    space: Space,
) : PhotoMap {
    internal val number = Native.brightness(width, height, space.isDisplayP3)

    override fun add(
        pixels: ByteArray,
        rows: Rows,
    ): Unit = Native.surveyBrightness(number, pixels, rows.first, rows.count, rows.width, rows.height)

    /** The brightness is the root of the light of a pixel times the first number plus the second. */
    public fun texture(): Texture = Texture(Native.brightnessWidth(number), Native.brightnessMap(number))

    override fun close(): Unit = Native.closeBrightness(number)
}

/** What colour a photo has around each place, for the colour ranges of its masks. */
public class TintMap(
    width: Int,
    height: Int,
    space: Space,
) : PhotoMap {
    internal val number = Native.tints(width, height, space.isDisplayP3)

    override fun add(
        pixels: ByteArray,
        rows: Rows,
    ): Unit = Native.surveyTints(number, pixels, rows.first, rows.count, rows.width, rows.height)

    /**
     * What the roots of the light of a pixel are multiplied with, and what is added: in the upper half for how red it is
     * and in the lower one for how yellow.
     */
    public fun texture(): Texture = Texture(Native.tintWidth(number), Native.tintMap(number))

    override fun close(): Unit = Native.closeTints(number)
}

/**
 * Two rows of three numbers for a shader, which take how red and how yellow a pixel is and 1 to where the colours of the
 * range are within 1 of the middle; it fades up to 2.
 */
public val TintRange.rows: FloatArray get() = Native.tintRows(red, yellow, tolerance)

/** What its colour looks like, as Android has colours. */
public val TintRange.swatch: Int get() = Native.swatch(red, yellow) or (0xff shl 24)

/** Where a subject of a photo is, down to its edges, for the masks that are of it. */
public class SubjectEdges private constructor(
    internal val number: Long,
) : PhotoMap {
    override fun add(
        pixels: ByteArray,
        rows: Rows,
    ): Unit = Native.surveySubjectEdges(number, pixels, rows.first, rows.count, rows.width, rows.height)

    /**
     * How much of the subject a pixel is follows from the roots of its light times the first three numbers plus the fourth.
     */
    public fun texture(): Texture = Texture(Native.subjectEdgesWidth(number), Native.subjectEdgesMap(number))

    override fun close(): Unit = Native.closeSubjectEdges(number)

    public companion object {
        /** For a photo of this size, in which the subject [is][found] as the server found it; null for what is no map. */
        public fun of(
            found: Cells,
            width: Int,
            height: Int,
        ): SubjectEdges? =
            Native
                .subjectEdges(found.bytes, found.width, found.height, width, height)
                .takeIf { it != 0L }
                ?.let(::SubjectEdges)
    }
}

/** How much of a mask is where as if nothing were of the subject it is of, and as if all were. */
public class Coverage internal constructor(
    public val without: Cells,
    /** Null for a mask that is not of any. */
    public val with: Cells?,
)

/** Where the masks of a photo of this size are. It keeps what takes a while to work out. */
public class MaskPlaces(
    width: Int,
    height: Int,
) : AutoCloseable {
    internal val number = Native.maskPlaces(width, height)
    private val across by lazy { Native.coverageWidth(number) }

    /** Lets masks be of the subject that they have under this [name], which goes up to these [edges]. */
    public fun learn(
        name: String,
        edges: SubjectEdges,
    ): Unit = Native.learnEdges(number, name, edges.number)

    /** Frees what there is of the subject that masks have under this [name]. */
    public fun forget(name: String): Unit = Native.forgetEdges(number, name)

    /** How much of a [mask] is where, in 255 steps, without its ranges. */
    public fun coverage(mask: Mask): Coverage {
        val cells = Native.coverage(number, mask.text)
        if (mask.anySubject == null) return Coverage(Cells(across, cells), null)
        val (without, with) =
            listOf(0, 1).map { cells.size / 2 * it }.map {
                cells.copyOfRange(it, it + cells.size / 2)
            }
        return Coverage(Cells(across, without), Cells(across, with))
    }

    /**
     * The same as it shows: with each of its ranges once there is a map for it, and a [stroke] that is being drawn in one
     * [shape] of it.
     */
    public fun area(
        mask: Mask,
        shape: Int,
        stroke: BrushStroke?,
        brightness: BrightnessMap?,
        tints: TintMap?,
    ): Cells {
        val drawn = stroke?.let { FORMAT.encodeToString(it) }
        val maps = (brightness?.number ?: 0L) to (tints?.number ?: 0L)
        return Cells(across, Native.maskArea(number, mask.text, shape, drawn, maps.first, maps.second))
    }

    override fun close(): Unit = Native.closeMaskPlaces(number)
}

/**
 * The [masks] of a photo with their [places], and the maps their ranges need if they have any. One without the map for a
 * range of it does nothing.
 */
public class PhotoMasks(
    internal val masks: List<Mask>,
    internal val places: MaskPlaces,
    internal val brightness: BrightnessMap?,
    internal val tints: TintMap?,
)
