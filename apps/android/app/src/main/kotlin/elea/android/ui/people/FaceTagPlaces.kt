package elea.android.ui.people

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import elea.core.Area

/** A face to put a tag at: where its [frame] is, how large its [tag] is, and whose turn it is where room is short. */
internal class Tagged(
    val frame: Rect,
    val tag: Size,
    /** Lower comes first. */
    val rank: Int,
)

/** A tag that would cover more than this share of itself with other faces is left out. */
private const val TOLERATED = 0.12f

/** A tag that would cover more than this share of its own face is left out, as on the small faces of a crowd. */
private const val COVERED = 0.3f

/** What it costs a tag to cover a part of its own face, as a share of covering another. */
private const val OWN = 0.25f

/** What each step down the order of preferred places costs, as a share of the tag. */
private const val PREFERENCE = 0.01f

/** Where this part of a photo is that is shown at [photo]. */
internal fun Area.on(photo: Rect): Rect =
    Rect(
        Offset(photo.left + (left * photo.width).toFloat(), photo.top + (top * photo.height).toFloat()),
        Size((width * photo.width).toFloat(), (height * photo.height).toFloat()),
    )

/** What both cover; null when that is nothing. */
internal fun Rect.shared(other: Rect): Rect? = if (overlaps(other)) intersect(other) else null

private fun Rect.sharedArea(other: Rect): Float = shared(other)?.let { it.width * it.height } ?: 0f

/** Moved into [bounds], to their start where it is larger. */
private fun Rect.pushedInto(bounds: Rect): Rect =
    Rect(
        Offset(
            maxOf(bounds.left, minOf(left, bounds.right - width)),
            maxOf(bounds.top, minOf(top, bounds.bottom - height)),
        ),
        size,
    )

/** The places for a tag, the preferred first: under the face, over it, beside it, and at the foot of its frame. */
private fun candidates(
    frame: Rect,
    tag: Size,
    gap: Float,
): List<Rect> {
    val centre = frame.center.x - tag.width / 2
    val middle = frame.center.y - tag.height / 2
    val under = frame.bottom + gap
    val over = frame.top - gap - tag.height
    return listOf(
        Offset(centre, under),
        Offset(centre, over),
        Offset(frame.left, under),
        Offset(frame.right - tag.width, under),
        Offset(frame.left, over),
        Offset(frame.right - tag.width, over),
        Offset(frame.right + gap, middle),
        Offset(frame.left - gap - tag.width, middle),
        Offset(centre, frame.bottom - gap - tag.height),
    ).map { Rect(it, tag) }
}

/**
 * Where the tags of [faces] go within [bounds], each [gap] away from its frame: near their faces, never over one another
 * and hardly over other faces. A face whose tag finds no such place has null, as in a crowd; its frame has to do.
 */
internal fun placeTags(
    faces: List<Tagged>,
    bounds: Rect,
    gap: Float,
): List<Rect?> {
    val placed = arrayOfNulls<Rect>(faces.size)
    val order =
        faces.indices.sortedWith(
            compareBy<Int> { faces[it].rank }.thenByDescending { faces[it].frame.width * faces[it].frame.height },
        )
    for (index in order) {
        val face = faces[index]
        val area = face.tag.width * face.tag.height
        if (area == 0f || face.tag.width > bounds.width || face.tag.height > bounds.height) continue
        val most = face.frame.width * face.frame.height * COVERED
        var best: Rect? = null
        var least = Float.POSITIVE_INFINITY
        candidates(face.frame, face.tag, gap).forEachIndexed { step, candidate ->
            val box = candidate.pushedInto(bounds)
            if (placed.any { it != null && it.overlaps(box) }) return@forEachIndexed
            val others = faces.sumOf { if (it === face) 0.0 else box.sharedArea(it.frame).toDouble() }.toFloat()
            val own = box.sharedArea(face.frame)
            if (others > area * TOLERATED || own > most) return@forEachIndexed
            val cost = others + own * OWN + step * PREFERENCE * area
            if (cost < least) {
                least = cost
                best = box
            }
        }
        placed[index] = best
    }
    return placed.asList()
}
