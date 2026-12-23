package elea.android.ui.people

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import elea.core.Area
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FaceTagPlacesTest {
    private val bounds = box(0, 0, 1000, 800)
    private val tag = Size(80f, 24f)

    private fun box(
        left: Int,
        top: Int,
        width: Int,
        height: Int,
    ) = Rect(Offset(left.toFloat(), top.toFloat()), Size(width.toFloat(), height.toFloat()))

    private fun place(
        vararg faces: Tagged,
        bounds: Rect = this.bounds,
    ) = placeTags(faces.toList(), bounds, gap = 6f)

    private fun tagged(
        frame: Rect,
        tag: Size = this.tag,
        rank: Int = 0,
    ) = Tagged(frame, tag, rank)

    private fun covered(
        one: Rect,
        other: Rect,
    ) = one.shared(other)?.let { it.width * it.height } ?: 0f

    private fun Rect.isWithin(outer: Rect) =
        left >= outer.left && top >= outer.top && right <= outer.right && bottom <= outer.bottom

    @Test
    fun `a place in the photo is found in the pixels it takes`() {
        val photo = Rect(Offset(-100f, 50f), Size(2000f, 1000f))
        assertEquals(box(900, 300, 200, 200), Area(0.5, 0.25, 0.1, 0.2).on(photo))
    }

    @Test
    fun `a tag goes under its face, or over one at the foot`() {
        assertEquals(listOf(box(410, 426, 80, 24)), place(tagged(box(400, 300, 100, 120))))
        assertEquals(listOf(box(410, 650, 80, 24)), place(tagged(box(400, 680, 100, 120))))
    }

    @Test
    fun `a tag stays in the photo at its sides, and within a face that fills it`() {
        val frames =
            listOf(box(-60, 300, 70, 90), box(980, 300, 70, 90), box(0, 0, 40, 50), box(960, 750, 60, 90)) +
                box(-500, -500, 2000, 1800)
        for (frame in frames) assertTrue("$frame", checkNotNull(place(tagged(frame)).single()).isWithin(bounds))
    }

    @Test
    fun `tags make way for other faces and one another`() {
        // The place under the upper face is taken by the lower one.
        val (upper, lower) = box(400, 200, 100, 120) to box(395, 322, 110, 120)
        val (first, second) = place(tagged(upper), tagged(lower)).map(::checkNotNull)
        assertFalse(first.overlaps(second))
        assertTrue(covered(first, lower) < 80 * 24 * 0.12f)
        assertTrue(covered(second, upper) < 80 * 24 * 0.12f)
    }

    @Test
    fun `where room is short those with a name come first`() {
        val narrow = box(0, 0, 120, 60)
        val wide = Size(110f, 24f)
        val (unnamed, named) =
            place(
                tagged(box(0, 0, 60, 30), wide, rank = 2),
                tagged(box(60, 0, 60, 30), wide),
                bounds = narrow,
            )
        assertNull(unnamed)
        assertTrue(named != null)
        assertNull(place(tagged(box(0, 0, 60, 30), Size(121f, 24f)), bounds = narrow).single())
    }

    @Test
    fun `no tag covers another in a crowd, and most have one`() {
        val crowd = Array(40) { tagged(box(it % 8 * 120 + 10, it / 8 * 150 + 10, 70, 85)) }
        val placed = place(*crowd).filterNotNull()
        assertTrue("${placed.size}", placed.size > 30)
        placed.forEachIndexed { index, one ->
            assertTrue(placed.drop(index + 1).none(one::overlaps))
        }
    }

    @Test
    fun `without faces there are no tags`() = assertEquals(emptyList<Rect?>(), place())
}
