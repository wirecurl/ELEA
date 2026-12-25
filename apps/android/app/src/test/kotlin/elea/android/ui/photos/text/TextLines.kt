package elea.android.ui.photos.text

import androidx.compose.ui.geometry.Offset
import elea.store.Spot
import elea.store.TextLine
import elea.store.TextWord

/** Every character ten wide. */
internal val TensWide = Letters { text -> FloatArray(text.length) { (it + 1) * 10f } }

/** A line whose words are as wide as they have characters, and a space between them. */
internal fun textLine(
    text: String,
    left: Double = 0.1,
    top: Double = 0.1,
    width: Double = 0.5,
    height: Double = 0.05,
    goesOn: Boolean = false,
): TextLine {
    var at = 0
    val words =
        text.split(' ').map { word ->
            val (start, end) = at to at + word.length
            at = end + 1
            TextWord(word, start.toDouble() / text.length, end.toDouble() / text.length)
        }
    val (right, bottom) = left + width to top + height
    return TextLine(listOf(Spot(left, top), Spot(right, top), Spot(right, bottom), Spot(left, bottom)), words, goesOn)
}

/** This line where [to] takes each point of the photo. */
internal fun TextLine.moved(to: (Spot) -> Spot): TextLine = copy(corners = corners.map(to))

/** A point in parts of the width and height of a photo of this [aspect]. */
internal fun at(
    x: Double,
    y: Double,
    aspect: Float = 2f,
) = Offset(x.toFloat(), y.toFloat() / aspect)
