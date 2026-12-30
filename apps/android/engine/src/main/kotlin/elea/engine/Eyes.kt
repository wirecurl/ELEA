package elea.engine

import elea.core.Place
import elea.core.RedEye
import kotlinx.serialization.Serializable

/** Whether a photo of this size may have all of these. */
public fun List<RedEye>.areEyes(
    width: Int,
    height: Int,
): Boolean = Native.areEyes(FORMAT.encodeToString(this), width, height)

/**
 * A place in a photo where somebody points at a red pupil, which may be up to [reach] away, as in `crates/retouch`. It
 * begins in the preview. Lengths are parts of the longer side of the photo.
 */
@Serializable
public data class EyeSearch(
    val at: Place,
    val reach: Double,
    /** The longer side of the preview that was not sure, for a search in the file; 0 for one in the preview. */
    val unsure: Int = 0,
) {
    /** The part of a picture of this size that [run] has to be given. */
    public fun area(
        width: Int,
        height: Int,
    ): Part {
        val (left, top, right, bottom) = Native.eyeArea(at.x, at.y, reach, unsure, width, height)
        return Part(left, top, right, bottom)
    }

    /** Looks at the RGBA [pixels] of a [part] of a picture of this size. */
    public fun run(
        pixels: ByteArray,
        part: Part,
        width: Int,
        height: Int,
    ): EyeFound {
        val found =
            part.run { Native.findEye(at.x, at.y, reach, unsure, pixels, left, top, right, bottom, width, height) }
        val eye = if (found.size > 1) RedEye(Place(found[1], found[2]), found[3], found[4]) else null
        return EyeFound(eye, isSure = found[0] == 1.0)
    }
}

/** What is there. */
public data class EyeFound(
    val eye: RedEye?,
    /** Otherwise the file has to tell. */
    val isSure: Boolean,
)
