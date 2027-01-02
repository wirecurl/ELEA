package elea.android.ui.photos.edit

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import elea.core.PhotoSize
import elea.core.Place
import elea.core.RedEye
import elea.core.Retouch
import elea.core.RetouchPiece
import elea.core.RetouchSpot
import elea.engine.CropGrip
import elea.engine.Part
import elea.engine.PhotoDraft
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import kotlin.math.roundToInt

private const val PREVIEW = 2048

class CloseUpTest {
    private val size = PhotoSize(8000, 6000)
    private val state = EditorState(Step(PhotoDraft(size))).apply { stage = Rect(0f, 0f, 800f, 600f) }
    private val zoom = StageZoom()

    private fun cut() = cutOf(state, zoom, PREVIEW)

    private fun assertNear(
        expected: Rect,
        actual: Rect?,
    ) {
        checkNotNull(actual)
        val off = listOf(expected.topLeft - actual.topLeft, expected.bottomRight - actual.bottomRight)
        assertEquals("$expected and $actual", 0f, off.maxOf { it.getDistance() }, 1e-3f)
    }

    private fun assertNear(
        expected: Offset,
        actual: Offset,
    ) = assertEquals("$expected and $actual", 0f, (expected - actual).getDistance(), 1e-5f)

    @Test
    fun `nothing is read while the preview has enough`() {
        assertNull(cut())
        zoom.pinch(state, Offset(400f, 300f), Offset.Zero, 2.8f)
        assertNull("a little less does not show", cut())
        zoom.pinch(state, Offset(400f, 300f), Offset.Zero, 1.1f)
        assertEquals("no more than the screen shows", 2, cut()?.every)
        zoom.pinch(state, Offset(400f, 300f), Offset.Zero, 0.01f)
        assertNull(cut())
    }

    @Test
    fun `a photo no larger than its preview has no more to read`() {
        zoom.pinch(state, Offset(400f, 300f), Offset.Zero, 20f)
        assertNull(cutOf(state, zoom, size.width))
    }

    @Test
    fun `it is the part on the screen, also of a photo that is turned, mirrored and cropped`() {
        // Ten times as large, a tenth of it shows.
        zoom.pinch(state, Offset.Zero, Offset.Zero, 10f)
        assertEquals(1, cut()?.every)
        assertNear(Rect(0f, 0f, 0.1f, 0.1f), cut()?.area)
        state.change(state.draft.flipped())
        assertNear(Rect(0.9f, 0f, 1f, 0.1f), cut()?.area)
        state.change(PhotoDraft(size).turned(1))
        val turned = checkNotNull(cut()).area
        assertEquals("the lower left of the file is in the corner now", Offset(0f, 1f), turned.bottomLeft)
        state.change(PhotoDraft(size).dragged(CropGrip(-1, 0), 4000.0, 0.0))
        assertEquals("the crop begins in the middle", 0.5f, checkNotNull(cut()).area.left, 1e-3f)
    }

    @Test
    fun `it never takes more pixels than there is memory for`() {
        val whole = Cut(Rect(0f, 0f, 1f, 1f), 1)
        assertEquals("48 million", whole, whole.within(48_000_000, size))
        assertEquals(2, whole.within(47_000_000, size).every)
        assertEquals(4, whole.within(3_000_000, size).every)
    }

    @Test
    fun `with some more around it, small moves need nothing new`() {
        val seen = Cut(Rect(0.5f, 0.5f, 0.6f, 0.6f), 1)
        val read = seen.grown(48_000_000, size)
        assertNear(Rect(0.475f, 0.475f, 0.625f, 0.625f), read.area)
        assertTrue(read.serves(seen))
        assertTrue(read.serves(seen.copy(area = seen.area.translate(0.02f, -0.02f))))
        assertFalse(read.serves(seen.copy(area = seen.area.translate(0.03f, 0f))))
        assertTrue("fewer pixels will do", read.serves(seen.copy(every = 2)))
        assertFalse(read.copy(every = 2).serves(seen))
        assertNear(seen.area, seen.grown(480_000, size).area)
        val corner = Cut(Rect(0.9f, 0f, 1f, 0.1f), 1).grown(48_000_000, size).area
        assertNear("at the edge it reaches further inwards", Rect(0.85f, 0f, 1f, 0.15f), corner)
        assertNear(Rect(0f, 0f, 1f, 1f), Cut(Rect(0f, 0.1f, 1f, 0.9f), 2).grown(48_000_000, size).area)
    }

    private fun assertNear(
        message: String,
        expected: Rect,
        actual: Rect,
    ) = assertTrue("$message: $actual", (expected.topLeft - actual.topLeft).getDistance() < 1e-3f)

    @Test
    fun `whichever way the camera was held, a pixel comes to where it shows`() {
        val file = IntSize(400, 300)
        // Where the first pixel of the file shows, and the one at the end of its first row.
        val places =
            mapOf(
                1 to (Offset(0f, 0f) to Offset(1f, 0f)),
                2 to (Offset(1f, 0f) to Offset(0f, 0f)),
                3 to (Offset(1f, 1f) to Offset(0f, 1f)),
                4 to (Offset(0f, 1f) to Offset(1f, 1f)),
                5 to (Offset(0f, 0f) to Offset(0f, 1f)),
                6 to (Offset(1f, 0f) to Offset(1f, 1f)),
                7 to (Offset(1f, 1f) to Offset(1f, 0f)),
                8 to (Offset(0f, 1f) to Offset(0f, 0f)),
            )
        for ((orientation, ends) in places) {
            val posture = Posture.of(orientation)
            val lie = posture.lie(IntRect(0, 0, 400, 300), file, IntSize(200, 150))
            assertNear(ends.first, lie.corner)
            assertNear(ends.second, lie.corner + lie.across * 200f)
        }
        assertEquals("without a word of the camera", Posture.of(1), Posture.of(0))
    }

    @Test
    fun `what is read for a part lies where that shows`() {
        val file = IntSize(4096, 3072)
        val area = Rect(0.25f, 0.5f, 0.5f, 0.75f)
        for (orientation in 1..8) {
            val posture = Posture.of(orientation)
            val read = pixelsOf(posture.inFile(area), file, every = 4)
            val pixels = IntSize(read.width / 4, read.height / 4)
            val lie = posture.lie(read, file, pixels)
            val end = lie.corner + lie.across * pixels.width.toFloat() + lie.down * pixels.height.toFloat()
            val shown =
                Rect(
                    minOf(lie.corner.x, end.x),
                    minOf(lie.corner.y, end.y),
                    maxOf(lie.corner.x, end.x),
                    maxOf(lie.corner.y, end.y),
                )
            assertNear(area, shown)
        }
    }

    @Test
    fun `whole squares of pixels are read, and none outside the file`() {
        val file = IntSize(1001, 999)
        assertEquals(IntRect(0, 0, 1001, 999), pixelsOf(Rect(0f, 0f, 1f, 1f), file, every = 8))
        assertEquals(IntRect(0, 0, 256, 256), pixelsOf(Rect(0.1f, 0.1f, 0.2f, 0.2f), file, every = 8))
        assertEquals(IntRect(96, 96, 208, 208), pixelsOf(Rect(0.1f, 0.1f, 0.2f, 0.2f), file))
        assertEquals("the last square", IntRect(992, 992, 1001, 999), pixelsOf(Rect(1f, 1f, 1f, 1f), file))
    }

    @Test
    fun `whichever way the camera was held, the same pixels are read for a part as for its area`() {
        for (orientation in 1..8) {
            val posture = Posture.of(orientation)
            val file = if (posture.swaps) IntSize(128, 256) else IntSize(256, 128)
            val part = Part(16, 32, 80, 64)
            val area = posture.inFile(Rect(part.left / 256f, part.top / 128f, part.right / 256f, part.bottom / 128f))
            val read = pixelsOf(area, file).run { Part(left, top, right, bottom) }
            assertEquals(read, posture.inFile(part, 256, 128))
        }
    }

    @Test
    fun `whichever way the camera was held, spots and eyes stay on what they were made for`() {
        val spot =
            RetouchSpot(
                0.01,
                pieces = listOf(RetouchPiece(listOf(Place(0.2, 0.1), Place(0.3, 0.6)), Place(0.1, -0.05))),
            )
        for (orientation in 1..8) {
            val posture = Posture.of(orientation)
            val (wide, high) = if (posture.swaps) 0.75 to 1.0 else 1.0 to 0.75
            val eye = RedEye(Place(0.3, 0.6), radius = 0.01, least = 1.5)
            val (spots, eyes) = posture.inFile(Retouch(listOf(spot), listOf(eye)), wide, high)
            val piece = spots.single().pieces.single()

            fun placeOf(
                at: Place,
                more: Place = Place(0.0, 0.0),
            ) = Offset(((at.x + more.x) / wide).toFloat(), ((at.y + more.y) / high).toFloat())
            val (inWide, inHigh) = if (posture.swaps) high to wide else wide to high

            fun shown(
                at: Place,
                more: Place = Place(0.0, 0.0),
            ): Offset {
                val pixels = IntSize((inWide * 400).roundToInt(), (inHigh * 400).roundToInt())
                val lie = posture.lie(IntRect(0, 0, pixels.width, pixels.height), pixels, pixels)
                return lie.corner + lie.across * ((at.x + more.x) * 400).toFloat() +
                    lie.down * ((at.y + more.y) * 400).toFloat()
            }
            val made = spot.pieces.single()
            made.points.zip(piece.points).forEach { (shows, own) -> assertNear(placeOf(shows), shown(own)) }
            assertNear(placeOf(made.points[0], made.from), shown(piece.points[0], piece.from))
            assertEquals(eye.copy(at = piece.points[1]), eyes.single())
        }
    }

    @Test
    fun `what is missing for spots is read in few parts that are not too large`() {
        fun square(
            column: Int,
            row: Int,
        ) = Part(column * 64, row * 64, column * 64 + 64, row * 64 + 64)
        val near = listOf(square(3, 1), square(1, 2), square(2, 2))
        val far = listOf(square(0, 90), square(80, 90))
        assertEquals(
            listOf(Part(64, 64, 256, 192) to near, far[0] to far.take(1), far[1] to far.drop(1)),
            (near + far).together(100_000),
        )
        assertEquals("all at once", 1, (near + far).together(40_000_000).size)
        assertEquals("each by itself", (near + far).map { it to listOf(it) }, (near + far).together(1))
        assertEquals(emptyList<Part>(), emptyList<Part>().together(100).map { it.first })
    }
}
