package elea.android.ui.photos.viewer

import androidx.compose.ui.geometry.Offset
import elea.core.Area
import elea.core.Perspective
import elea.core.PhotoEdit
import elea.core.PhotoSize
import org.junit.Assert.assertEquals
import org.junit.Test

class OriginalTest {
    private val size = PhotoSize(4000, 3000)
    private val room = Frame(1000f, 2000f, 1f)

    private fun framed(edit: PhotoEdit): Pair<Original, Frame> {
        val (width, height) = edit.sizeOf(size)
        return Original(size, edit) to room.copy(aspect = width / height.toFloat())
    }

    private fun assertNear(
        expected: Zoom,
        actual: Zoom,
    ) {
        assertEquals(expected.scale, actual.scale, 0.01f)
        assertEquals(expected.x, actual.x, 0.001f)
        assertEquals(expected.y, actual.y, 0.001f)
    }

    /** Where the point [x], [y] of a picture, from 0 to 1, is on the screen. */
    private fun Frame.onScreen(
        zoom: Zoom,
        x: Double,
        y: Double,
    ) = place(zoom).let { Offset(it.left + x.toFloat() * it.width, it.top + y.toFloat() * it.height) }

    @Test
    fun `what is seen stays where it is and as large, however the photo is edited`() {
        val crop = Area(0.3, 0.2, 0.5, 0.4)
        val edits =
            listOf(
                PhotoEdit.NONE,
                PhotoEdit(crop = crop),
                PhotoEdit(quarterTurns = 2, crop = crop),
                PhotoEdit(mirrored = true, crop = crop),
            )
        for (edit in edits) {
            val (original, edited) = framed(edit)
            val zoom = Zoom(5f, 0.45f, 0.55f)
            val taken = original.zoomFrom(edited, zoom)
            assertNear(zoom, original.zoomTo(edited, taken))

            // Turns and mirrors are about the middle of the screen, which shows the same.
            val spot = edit.partAt(Area(zoom.x.toDouble(), zoom.y.toDouble(), 0.0, 0.0), size)
            val middle = edited.copy(aspect = original.aspect).onScreen(taken, spot.left, spot.top)
            assertEquals("$edit", 0f, (middle - Offset(500f, 1000f)).getDistance(), 1f)
            val pixel = edited.place(zoom).width / (edit.crop.width.toFloat() * size.width)
            assertEquals("$edit", pixel, edited.copy(aspect = original.aspect).place(taken).width / size.width, 0.01f)
        }
    }

    @Test
    fun `in perspective the middle of the screen stays and is as large there`() {
        val crop = Area(0.2, 0.2, 0.6, 0.6)
        for (edit in listOf(PhotoEdit(crop = crop), PhotoEdit(quarterTurns = 2, mirrored = true, crop = crop))) {
            val tilted = edit.copy(perspective = Perspective(60.0, -40.0))
            val (original, edited) = framed(tilted)
            val zoom = Zoom(5f, 0.3f, 0.7f)
            val taken = original.zoomFrom(edited, zoom)
            assertNear(zoom, original.zoomTo(edited, taken))

            // A small square around the middle covers as much of the screen in both.
            val side = 0.001
            val spot = tilted.partAt(Area(zoom.x.toDouble(), zoom.y.toDouble(), 0.0, 0.0), size)
            val small = Area(spot.left - side / 2, spot.top - side / 2, side, side)
            val shown = tilted.placeOf(small, size).run { width * height } * edited.place(zoom).run { width * height }
            val before = side * side * edited.copy(aspect = original.aspect).place(taken).run { width * height }
            assertEquals("$tilted", 1.0, shown / before, 0.1)
        }
    }

    @Test
    fun `a photo on its side is as large as its original`() {
        val (original, edited) = framed(PhotoEdit(quarterTurns = 1))
        // 3000 pixels are as wide as the room there, 4000 here.
        assertNear(Zoom(4f * 4 / 3, 0.4f, 0.5f), original.zoomFrom(edited, Zoom(4f, 0.5f, 0.4f)))
    }

    @Test
    fun `one that fits stays so, and so does all without room`() {
        val (original, edited) = framed(PhotoEdit(crop = Area(0.0, 0.0, 0.2, 0.2)))
        assertEquals(Zoom(), original.zoomFrom(edited, Zoom()))
        assertEquals(Zoom(), original.zoomTo(edited, Zoom()))
        val nowhere = edited.copy(width = 0f)
        assertEquals(Zoom(), original.zoomFrom(nowhere, Zoom(3f)))
        assertEquals(Zoom(), original.zoomTo(nowhere, Zoom(3f)))
    }

    @Test
    fun `where the photo has nothing of what the original shows is its nearest edge`() {
        val (original, edited) = framed(PhotoEdit(crop = Area(0.5, 0.0, 0.5, 1.0)))
        val zoom = original.zoomTo(edited, Zoom(8f, 0.1f, 0.5f))
        assertEquals(0f, edited.place(zoom).left, 0.5f)
    }

    @Test
    fun `another edit shows the same part as large, and leads back`() {
        val from = PhotoEdit(quarterTurns = 1, crop = Area(0.1, 0.1, 0.8, 0.8))
        val to = PhotoEdit(mirrored = true, crop = Area(0.2, 0.2, 0.7, 0.6))
        val (original, edited) = framed(from)
        val other = OtherEdit(size, from, to)
        val zoom = Zoom(5f, 0.45f, 0.55f)
        val seen = other.zoomFrom(edited, zoom)
        assertNear(zoom, other.zoomTo(edited, seen))

        fun Zoom.spotOf(edit: PhotoEdit) = edit.partAt(Area(x.toDouble(), y.toDouble(), 0.0, 0.0), size)
        assertEquals(zoom.spotOf(from).left, seen.spotOf(to).left, 0.001)
        assertEquals(zoom.spotOf(from).top, seen.spotOf(to).top, 0.001)
        val taken = original.zoomFrom(edited, zoom)
        assertNear(taken, Original(size, to).zoomFrom(edited.copy(aspect = other.aspect), seen))
    }

    @Test
    fun `the same edit moves nothing, and a photo that fits still does`() {
        val edit = PhotoEdit(crop = Area(0.1, 0.1, 0.5, 0.8))
        val (_, edited) = framed(edit)
        assertNear(Zoom(5f, 0.45f, 0.55f), OtherEdit(size, edit, edit).zoomFrom(edited, Zoom(5f, 0.45f, 0.55f)))
        assertEquals(Zoom(), OtherEdit(size, edit, PhotoEdit.NONE).zoomFrom(edited, Zoom()))
        assertEquals(Zoom(), OtherEdit(size, edit, PhotoEdit.NONE).zoomTo(edited, Zoom()))
    }
}
