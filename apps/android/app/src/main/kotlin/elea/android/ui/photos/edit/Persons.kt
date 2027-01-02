package elea.android.ui.photos.edit

import android.graphics.Bitmap
import androidx.core.graphics.createBitmap
import elea.core.PhotoPerson
import elea.core.Place
import elea.core.Subject
import elea.core.SubjectKind
import elea.engine.Cells
import elea.engine.CropBox
import elea.engine.PhotoDraft
import java.nio.ByteBuffer
import kotlin.math.max

/** From so much on, 0 to 255, a cell belongs to somebody. */
private const val THEIRS = 128

/** How much of a cut-out of somebody tall is left free above them. */
private const val AIR = 0.08

/** Somebody the server told apart in a photo, and how much of each place in it is theirs. */
internal class FoundPerson(
    val person: PhotoPerson,
    val cells: Cells,
) {
    val subject = Subject(person.map, SubjectKind.PERSON)

    /** On them, for their letter; null where that is nowhere. */
    val middle: Place? = cells.middle()

    /** What lies over the photo where they are. */
    val tint: Bitmap by lazy {
        createBitmap(cells.width, cells.height, Bitmap.Config.ALPHA_8).also {
            it.copyPixelsFromBuffer(ByteBuffer.wrap(cells.bytes))
        }
    }
}

/** What somebody is called while one is chosen: a letter, as the masks have numbers, which follow another order. */
internal fun letterOf(index: Int): String = ('A' + index).toString()

/** The frame around somebody where a [draft] has the photo turned, straightened and tilted, in its pixels. */
internal fun PhotoPerson.frameIn(draft: PhotoDraft): CropBox {
    val way = draft.edit.projection(draft.size)
    val corners =
        listOf(left, left + width).flatMap { x ->
            listOf(top, top + height).map { y -> way.point(x * draft.size.width, y * draft.size.height) }
        }
    val (across, down) = corners.unzip()
    return CropBox(across.min(), down.min(), across.max() - across.min(), down.max() - down.min())
}

/**
 * What a cut-out that is [aspect] times as wide as high shows of somebody: all of them, or the upper part of somebody
 * taller than that, where their face is.
 */
internal fun CropBox.cutOut(aspect: Double): CropBox {
    val part = width / aspect
    return if (part >= height) this else copy(top = max(top - AIR * part, 0.0), height = part)
}

/** Who of these is at a [place] of the photo; null for nobody. */
internal fun List<FoundPerson>.at(place: Place): FoundPerson? =
    maxByOrNull { it.cells.at(place) }?.takeIf { it.cells.at(place) >= THEIRS }

private val Cells.long get() = max(width, height)

private fun Cells.at(place: Place): Int {
    val (column, row) = (place.x * long) to (place.y * long)
    if (column < 0 || row < 0 || column >= width || row >= height) return 0
    return part(row.toInt() * width + column.toInt())
}

private fun Cells.part(cell: Int) = bytes[cell].toInt() and 0xff

/** A place on somebody, as near to the middle of them as there is one: that itself may be hidden by somebody. */
private fun Cells.middle(): Place? {
    var (count, across, down) = Triple(0L, 0L, 0L)
    for (cell in bytes.indices) {
        if (part(cell) < THEIRS) continue
        count += 1
        across += cell % width
        down += cell / width
    }
    if (count == 0L) return null
    val (x, y) = across.toDouble() / count to down.toDouble() / count
    var (nearest, least) = 0 to Double.MAX_VALUE
    for (cell in bytes.indices) {
        if (part(cell) < THEIRS) continue
        val (aside, above) = cell % width - x to cell / width - y
        val off = aside * aside + above * above
        if (off < least) {
            nearest = cell
            least = off
        }
    }
    return Place((nearest % width + 0.5) / long, (nearest / width + 0.5) / long)
}
