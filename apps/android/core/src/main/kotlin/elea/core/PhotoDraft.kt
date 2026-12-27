package elea.core

import kotlin.math.abs
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import kotlin.math.sign

/** The ratios a crop can keep, with the longer side over the shorter one. */
public enum class CropRatio(
    internal val long: Double? = null,
) {
    FREE,

    /** That of the photo. */
    ORIGINAL,
    SQUARE(1.0),
    FOUR_TO_THREE(4 / 3.0),
    THREE_TO_TWO(3 / 2.0),
    SIXTEEN_TO_NINE(16 / 9.0),
    ;

    /** Whether it has a longer side, so that a crop can be across or upright. */
    public val hasOrientation: Boolean get() = this != FREE && this != SQUARE
}

/** The side or corner of a crop that is dragged: -1 for its left or top, 1 for its right or bottom, 0 for neither. */
public data class CropGrip(
    val across: Int,
    val down: Int,
)

/** A part of the photo as it is turned, in its pixels. */
public data class CropBox(
    val left: Double,
    val top: Double,
    val width: Double,
    val height: Double,
) {
    public val centreX: Double get() = left + width / 2
    public val centreY: Double get() = top + height / 2
}

/** Far below a pixel: a crop lying on an edge may still slide along it. */
internal const val HAIR = 1e-6

private const val STEPS_PER_DEGREE = 10

/** How far the shape of a crop may be from a ratio to be told as it. */
private const val NEAR_RATIO = 0.01

/** An edit of a photo of this [size] while it is made. */
public data class PhotoDraft(
    val size: PhotoSize,
    val mirrored: Boolean = false,
    val quarterTurns: Int = 0,
    val straighten: Double = 0.0,
    /** In the photo as its file is, before it is mirrored and turned. */
    val perspective: Perspective = Perspective(),
    /**
     * The crop as last drawn by hand. The ratio, the angle and the perspective only narrow it down for as long as they
     * are chosen, so trying them out loses nothing.
     */
    val area: Area = Area.WHOLE,
    val ratio: CropRatio = CropRatio.FREE,
    /** Whether the crop is taller than wide, for the ratios with a longer side. */
    val upright: Boolean = size.height > size.width,
) {
    /** The photo as it is turned, which the crop is measured in. */
    public val frame: PhotoSize get() = size.turned(quarterTurns)

    /** The width over the height that the crop is kept to, if any. */
    private val aspect: Double?
        get() {
            if (ratio == CropRatio.FREE) return null
            val long = ratio.long ?: (max(size.width, size.height).toDouble() / min(size.width, size.height))
            return if (upright) 1 / long else long
        }

    /** What is cut out, in pixels of the [frame]. */
    val crop: CropBox by lazy {
        val drawn = area.within(frame)
        fit(aspect?.let { reshape(drawn, it) } ?: drawn)
    }

    public val edit: PhotoEdit get() = lying.copy(crop = partOf(crop))

    /** How the photo lies in the [frame], uncropped. */
    private val lying get() = PhotoEdit(mirrored, quarterTurns, straighten, perspective = perspective)

    /** The perspective as the mirrored and turned photo has it. */
    public val tilt: Perspective get() = perspective.asSeen(mirrored, quarterTurns)

    /** What the crop has to stay within while there is a perspective. */
    private val edges: List<Edge>? by lazy { if (perspective.isNeutral) null else edgesOf(lying, size) }

    /** Whether the photo is large enough: a small one straightened far, or cut to 16:9, is not. */
    private val isPossible: Boolean get() = missing(crop).all { it <= HAIR }

    /** Turns what is shown clockwise by so many quarters. */
    public fun turned(quarters: Int): PhotoDraft =
        (0 until quarters.mod(4)).fold(this) { draft, _ ->
            val (left, top, width, height) = draft.area
            draft.copy(
                quarterTurns = (draft.quarterTurns + 1) % 4,
                area = Area(max(1 - top - height, 0.0), left, height, width),
                upright = !draft.upright,
            )
        }

    /** Flips what is shown left to right: its turns and its angle go the other way round. */
    public fun flipped(): PhotoDraft =
        copy(
            mirrored = !mirrored,
            quarterTurns = (4 - quarterTurns) % 4,
            // There is a -0.0, which is not equal to none.
            straighten = 0 - straighten,
            area = area.copy(left = max(1 - area.left - area.width, 0.0)),
        )

    /** Straightens by [degrees], in tenths of one, or as far towards it as the photo is large enough for. */
    public fun straightenedTo(degrees: Double): PhotoDraft {
        val wanted = (degrees.coerceIn(-MAX_STRAIGHTEN, MAX_STRAIGHTEN) * STEPS_PER_DEGREE).roundToInt()
        return generateSequence(wanted) { it - it.sign }
            .map { copy(straighten = it / STEPS_PER_DEGREE.toDouble()) }
            .first { it.straighten == 0.0 || it.isPossible }
    }

    /** Tilts what is shown one way by [amount], in whole numbers, or as far towards it as the photo is large enough for. */
    public fun tiltedTo(
        way: Tilt,
        amount: Double,
    ): PhotoDraft =
        generateSequence(amount.coerceIn(-MAX_TILT, MAX_TILT).roundToInt()) { it - it.sign }
            .map { copy(perspective = tilt.with(way, it.toDouble()).ofFile(mirrored, quarterTurns)) }
            .first { it.tilt[way] == 0.0 || it.isPossible }

    /** Straightens by [degrees] and tilts what is shown as [tilt] has it; null when the photo is too small for both. */
    public fun levelled(
        degrees: Double,
        tilt: Perspective,
    ): PhotoDraft? =
        copy(straighten = degrees, perspective = tilt.ofFile(mirrored, quarterTurns)).takeIf { it.isPossible }

    /** Keeps the crop to [ratio] from now on, across or upright as it is; null when the photo is too small for it. */
    public fun with(ratio: CropRatio): PhotoDraft? {
        val shape = (if (ratio == CropRatio.ORIGINAL) Area.WHOLE else area).within(frame)
        return copy(ratio = ratio, upright = shape.height > shape.width).takeIf { it.isPossible }
    }

    /** Null when the photo is too small for it. */
    public fun with(upright: Boolean): PhotoDraft? = copy(upright = upright).takeIf { it.isPossible }

    /** The ratio the crop has just now, whether it is kept to it or not; null when it is none of them. */
    public fun nearRatio(): CropRatio? {
        val shape = max(crop.width, crop.height) / min(crop.width, crop.height)
        return CropRatio.entries.firstOrNull { it.long != null && abs(shape / it.long - 1) < NEAR_RATIO }
    }

    /** Moves the crop by pixels of the photo, as far as it stays inside. */
    public fun moved(
        x: Double,
        y: Double,
    ): PhotoDraft {
        val start = crop
        val across = { from: CropBox -> from.copy(left = start.left + x) }
        val down = { from: CropBox -> from.copy(top = start.top + y) }
        return drawn(slide(start, listOf(across, down, across), ::excess))
    }

    /** Has the crop show the photo [factor] times as large around the point [x], [y], as far as there is enough of it. */
    public fun zoomed(
        factor: Double,
        x: Double,
        y: Double,
    ): PhotoDraft {
        val start = crop
        val most = min(start.width / smallest(frame.width), start.height / smallest(frame.height))
        val scale = 1 / min(factor, max(most, 1.0))
        val target =
            CropBox(
                x - (x - start.left) * scale,
                y - (y - start.top) * scale,
                start.width * scale,
                start.height * scale,
            )
        return drawn(fit(target))
    }

    /** Drags a side or corner of the crop by pixels of the photo, as far as it stays inside and is not too small. */
    public fun dragged(
        grip: CropGrip,
        x: Double,
        y: Double,
    ): PhotoDraft {
        val start = crop
        val limits = { box: CropBox -> excess(box) + missing(box) }
        val aspect = aspect
        if (aspect == null) {
            val across = { from: CropBox ->
                from.copy(
                    left = if (grip.across == -1) start.left + x else from.left,
                    width = start.width + grip.across * x,
                )
            }
            val down = { from: CropBox ->
                from.copy(
                    top = if (grip.down == -1) start.top + y else from.top,
                    height = start.height + grip.down * y,
                )
            }
            return drawn(slide(start, listOf(across, down, across), limits))
        }
        val wider = start.width + grip.across * x
        val higher = (start.height + grip.down * y) * aspect
        val wanted =
            if (grip.across == 0) {
                higher
            } else if (grip.down == 0) {
                wider
            } else {
                max(wider, higher)
            }
        val width = max(wanted, 0.0)
        val height = width / aspect
        // The opposite side or corner stays; of a side, the middle does.
        val target =
            CropBox(
                start.left + (1 - grip.across) / 2.0 * (start.width - width),
                start.top + (1 - grip.down) / 2.0 * (start.height - height),
                width,
                height,
            )
        return drawn(advance(start, target, limits))
    }

    private fun drawn(box: CropBox) = copy(area = partOf(box))

    private fun partOf(box: CropBox): Area {
        val left = (box.left / frame.width).coerceIn(0.0, 1.0)
        val top = (box.top / frame.height).coerceIn(0.0, 1.0)
        return Area(
            left,
            top,
            (box.width / frame.width).coerceIn(0.0, 1 - left),
            (box.height / frame.height).coerceIn(0.0, 1 - top),
        )
    }

    /**
     * How far a crop reaches over each of its limits: the frame, and the edges of the photo as it lies inside it. All
     * of them are linear in the crop's sides, which [advance] relies on.
     */
    private fun excess(box: CropBox): List<Double> {
        edges?.let { edges -> return edges.map { it.excess(box) } }
        val over =
            mutableListOf(
                -box.left,
                -box.top,
                box.left + box.width - frame.width,
                box.top + box.height - frame.height,
            )
        if (straighten == 0.0) return over
        val (sin, cos) = turn(straighten)
        for (cornerX in listOf(box.left, box.left + box.width)) {
            for (cornerY in listOf(box.top, box.top + box.height)) {
                val x = cornerX - frame.width / 2.0
                val y = cornerY - frame.height / 2.0
                val across = x * cos + y * sin
                val down = y * cos - x * sin
                over += listOf(across - frame.width / 2.0, -across - frame.width / 2.0)
                over += listOf(down - frame.height / 2.0, -down - frame.height / 2.0)
            }
        }
        return over
    }

    private fun missing(box: CropBox) = listOf(smallest(frame.width) - box.width, smallest(frame.height) - box.height)

    /** The crop inside the photo as it lies: as large as fits, and as close to where it was as it then can be. */
    private fun fit(box: CropBox): CropBox {
        edges?.let { return fitWithin(box, it) }
        val (middleX, middleY) = frame.width / 2.0 to frame.height / 2.0
        val largest =
            advance(around(middleX, middleY, 0.0, 0.0), around(middleX, middleY, box.width, box.height), ::excess)
        return advance(
            around(middleX, middleY, largest.width, largest.height),
            around(box.centreX, box.centreY, largest.width, largest.height),
            ::excess,
        )
    }

    /** The largest crop of [aspect] inside [box], or the smallest there may be. */
    private fun reshape(
        box: CropBox,
        aspect: Double,
    ): CropBox {
        val width = min(box.width, box.height * aspect)
        val height = width / aspect
        val grown = maxOf(1.0, smallest(frame.width) / width, smallest(frame.height) / height)
        return around(box.centreX, box.centreY, width * grown, height * grown)
    }

    public companion object {
        public fun of(
            edit: PhotoEdit,
            size: PhotoSize,
        ): PhotoDraft {
            val drawn = edit.crop.within(size.turned(edit.quarterTurns))
            return PhotoDraft(
                size,
                edit.mirrored,
                edit.quarterTurns,
                edit.straighten,
                edit.perspective,
                edit.crop,
                upright = drawn.height > drawn.width,
            )
        }
    }
}

private fun smallest(side: Int) = min(MIN_CROP, side.toDouble())

private fun Area.within(frame: PhotoSize) =
    CropBox(left * frame.width, top * frame.height, width * frame.width, height * frame.height)

internal fun around(
    x: Double,
    y: Double,
    width: Double,
    height: Double,
) = CropBox(x - width / 2, y - height / 2, width, height)

/** As far from [from] towards [to] as the [limits] allow, each of which says how far a crop is over it. */
private fun advance(
    from: CropBox,
    to: CropBox,
    limits: (CropBox) -> List<Double>,
): CropBox {
    val part =
        limits(from).zip(limits(to)).minOf { (before, after) ->
            val start = min(before, 0.0)
            if (after <= HAIR) 1.0 else start / (start - after)
        }

    fun mix(
        a: Double,
        b: Double,
    ) = a + (b - a) * part
    return CropBox(
        mix(from.left, to.left),
        mix(from.top, to.top),
        mix(from.width, to.width),
        mix(from.height, to.height),
    )
}

/** Goes from [box] as far as each of [steps] can, one after the other, so that it slides along an edge it meets. */
private fun slide(
    box: CropBox,
    steps: List<(CropBox) -> CropBox>,
    limits: (CropBox) -> List<Double>,
): CropBox = steps.fold(box) { from, step -> advance(from, step(from), limits) }
