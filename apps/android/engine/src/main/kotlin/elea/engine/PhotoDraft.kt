package elea.engine

import elea.core.Area
import elea.core.Perspective
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Tilt

/** The ratios a crop can keep, in the order `crates/android` has them in. */
public enum class CropRatio {
    FREE,

    /** That of the photo. */
    ORIGINAL,
    SQUARE,
    FOUR_TO_THREE,
    THREE_TO_TWO,
    SIXTEEN_TO_NINE,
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
    /** All of it, for [of]. Android keeps them through an update of the app. */
    public val numbers: DoubleArray
        get() =
            doubleArrayOf(
                size.width.toDouble(),
                size.height.toDouble(),
                if (mirrored) 1.0 else 0.0,
                quarterTurns.toDouble(),
                ratio.ordinal.toDouble(),
                if (upright) 1.0 else 0.0,
                straighten,
                perspective.vertical,
                perspective.horizontal,
                area.left,
                area.top,
                area.width,
                area.height,
            )

    /** The photo as it is turned, which the crop is measured in. */
    public val frame: PhotoSize get() = size.turned(quarterTurns)

    private val cut by lazy { Native.draftCrop(numbers) }

    /** What is cut out, in pixels of the [frame]. */
    public val crop: CropBox by lazy { CropBox(cut[0], cut[1], cut[2], cut[3]) }

    public val edit: PhotoEdit
        get() = PhotoEdit(mirrored, quarterTurns, straighten, Area(cut[4], cut[5], cut[6], cut[7]), perspective)

    /** The perspective as the mirrored and turned photo has it. */
    public val tilt: Perspective get() = perspective.asSeen(mirrored, quarterTurns)

    /** Turns what is shown clockwise by so many quarters. */
    public fun turned(quarters: Int): PhotoDraft = of(Native.turnedDraft(numbers, quarters.mod(4)))

    /** Flips what is shown left to right: its turns and its angle go the other way round. */
    public fun flipped(): PhotoDraft = of(Native.mirroredDraft(numbers))

    /** Straightens by [degrees], in tenths of one, or as far towards it as the photo is large enough for. */
    public fun straightenedTo(degrees: Double): PhotoDraft = of(Native.straightenedDraft(numbers, degrees))

    /** Tilts what is shown one way by [amount], in whole numbers, or as far towards it as the photo is large enough for. */
    public fun tiltedTo(
        way: Tilt,
        amount: Double,
    ): PhotoDraft = of(Native.tiltedDraft(numbers, way == Tilt.VERTICAL, amount))

    /** Straightens by [degrees] and tilts what is shown as [tilt] has it; null when the photo is too small for both. */
    public fun levelled(
        degrees: Double,
        tilt: Perspective,
    ): PhotoDraft? = orNull(Native.levelledDraft(numbers, degrees, tilt.vertical, tilt.horizontal))

    /** Keeps the crop to [ratio] from now on, across or upright as it is; null when the photo is too small for it. */
    public fun with(ratio: CropRatio): PhotoDraft? = orNull(Native.draftWithRatio(numbers, ratio.ordinal))

    /** Null when the photo is too small for it. */
    public fun with(upright: Boolean): PhotoDraft? = orNull(Native.draftWithUpright(numbers, upright))

    /** The ratio the crop has just now, whether it is kept to it or not; null when it is none of them. */
    public fun nearRatio(): CropRatio? = CropRatio.entries.getOrNull(Native.nearRatio(numbers))

    /** Moves the crop by pixels of the photo, as far as it stays inside. */
    public fun moved(
        x: Double,
        y: Double,
    ): PhotoDraft = dragged(CropGrip(0, 0), x, y)

    /** Has the crop show the photo [factor] times as large around the point [x], [y], as far as there is enough of it. */
    public fun zoomed(
        factor: Double,
        x: Double,
        y: Double,
    ): PhotoDraft = of(Native.zoomedDraft(numbers, factor, x, y))

    /** Drags a side or corner of the crop by pixels of the photo, as far as it stays inside and is not too small. */
    public fun dragged(
        grip: CropGrip,
        x: Double,
        y: Double,
    ): PhotoDraft = of(Native.draggedDraft(numbers, grip.across, grip.down, x, y))

    public companion object {
        /** How many [numbers] there are. */
        public const val NUMBERS: Int = 13

        public fun of(
            edit: PhotoEdit,
            size: PhotoSize,
        ): PhotoDraft {
            val frame = size.turned(edit.quarterTurns)
            return PhotoDraft(
                size,
                edit.mirrored,
                edit.quarterTurns,
                edit.straighten,
                edit.perspective,
                edit.crop,
                upright = edit.crop.height * frame.height > edit.crop.width * frame.width,
            )
        }

        /** The draft that had these [numbers]. */
        public fun of(numbers: DoubleArray): PhotoDraft =
            PhotoDraft(
                PhotoSize(numbers[0].toInt(), numbers[1].toInt()),
                mirrored = numbers[2] == 1.0,
                quarterTurns = numbers[3].toInt(),
                straighten = numbers[6],
                Perspective(numbers[7], numbers[8]),
                Area(numbers[9], numbers[10], numbers[11], numbers[12]),
                CropRatio.entries[numbers[4].toInt()],
                upright = numbers[5] == 1.0,
            )

        private fun orNull(numbers: DoubleArray) = if (numbers.isEmpty()) null else of(numbers)
    }
}
