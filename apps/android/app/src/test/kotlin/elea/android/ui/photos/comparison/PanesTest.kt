package elea.android.ui.photos.comparison

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.Zoom
import elea.core.PhotoSize
import kotlinx.serialization.Serializable
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.float
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.File

class PanesTest {
    @Serializable
    private class Cases(
        val views: List<Viewed>,
    )

    @Serializable
    private class Viewed(
        val name: String,
        val pane: List<Float>,
        val steps: List<List<JsonPrimitive>>,
        val view: List<Float>,
        val places: List<Placed>,
    )

    @Serializable
    private class Placed(
        val pane: List<Float>,
        val place: List<Float>,
    )

    private val json = Json { ignoreUnknownKeys = true }

    private fun frameOf(pane: List<Float>) = pane.let { (width, height, aspect) -> Frame(width, height, aspect) }

    private fun assertNear(
        name: String,
        expected: List<Float>,
        actual: List<Float>,
        off: Float,
    ) = expected.zip(actual).forEach { (one, other) -> assertEquals("$name: $expected, was $actual", one, other, off) }

    @Test
    fun `enlarges and moves the photos as the shared cases say`() {
        val file = File("../../../crates/protocol/comparison-cases.json")
        val views = json.decodeFromString<Cases>(file.readText()).views
        assertTrue(views.isNotEmpty())
        for (case in views) {
            val frame = frameOf(case.pane)
            val zoom =
                case.steps.fold(Zoom()) { zoom, step ->
                    val numbers = step.drop(1).map { it.float }
                    when (step.first().content) {
                        "zoom" -> numbers.let { (factor, x, y) -> frame.zoomAt(zoom, factor, Offset(x, y)) }
                        "pan" -> numbers.let { (x, y) -> frame.pan(zoom, Offset(x, y)) }
                        else -> error(step)
                    }
                }
            assertNear(case.name, case.view, listOf(zoom.scale, zoom.x, zoom.y), 1e-5f)
            for (placed in case.places) {
                val place = frameOf(placed.pane).placeIn(zoom)
                assertNear(case.name, placed.place, place.run { listOf(left, top, width, height) }, 0.01f)
            }
        }
    }

    @Test
    fun `the panes are in the middle of the room, those of the last row as well`() {
        assertEquals(
            "one above the other on an upright phone",
            listOf(Rect(0f, 0f, 1000f, 998f), Rect(0f, 1002f, 1000f, 2000f)),
            panesIn(1000, 2000, listOf(1.5f, 1.5f), gap = 4),
        )
        assertEquals(
            listOf(Rect(0f, 0f, 99f, 99f), Rect(101f, 0f, 200f, 99f), Rect(50f, 101f, 149f, 200f)),
            panesIn(200, 200, listOf(1f, 1f, 1f), gap = 2),
        )
        assertEquals(emptyList<Rect>(), panesIn(200, 200, emptyList(), gap = 2))
    }

    @Test
    fun `no pane leaves the room, however small that is`() {
        for ((width, height) in listOf(0 to 0, 3 to 3, 360 to 200, 5000 to 100)) {
            for (count in 1..12) {
                for (pane in panesIn(width, height, List(count) { 0.3f + it }, gap = 4)) {
                    assertTrue("$pane of $count", pane.width >= 0 && pane.height >= 0)
                    if (pane.isEmpty) continue
                    assertTrue("$pane in $width x $height", pane.left >= 0 && pane.top >= 0)
                    assertTrue("$pane in $width x $height", pane.right <= width && pane.bottom <= height)
                }
            }
        }
    }

    private val size = PhotoSize(8000, 6000)
    private val frame = Frame(800f, 600f, 8 / 6f)

    @Test
    fun `the file is read once the screen shows more than the preview has`() {
        for ((scale, isRead) in listOf(1f to false, 2.8f to false, 2.9f to true)) {
            assertEquals("$scale", isRead, frame.outgrows(Zoom(scale), wide = 2048))
            assertEquals("$scale", isRead, frame.cutOf(Zoom(scale), size, wide = 2048) != null)
        }
        val half = frame.cutOf(Zoom(5f), size, wide = 2048)
        assertEquals("only every other pixel shows", 2, half?.every)
        assertEquals("only what is seen", 0.2f, checkNotNull(half).area.width, 1e-5f)
        assertEquals(1, frame.cutOf(Zoom(10f), size, wide = 2048)?.every)
    }

    @Test
    fun `a photo no larger than its preview has no more to show`() {
        assertTrue(frame.outgrows(Zoom(8f), wide = 2048))
        assertNull(frame.cutOf(Zoom(8f), PhotoSize(2048, 1536), wide = 2048))
    }

    @Test
    fun `without room there is nothing to read`() {
        val none = Frame(0f, 0f, 1f)
        assertFalse(none.outgrows(Zoom(8f), wide = 2048))
        assertNull(none.cutOf(Zoom(8f), size, wide = 2048))
    }

    @Test
    fun `the memory is shared by the photos on the screen`() {
        fun megabytes(
            gigabytes: Int,
            many: Int,
        ) = (pixelsEach((gigabytes * 1024L) shl 20, many) * 4L) shr 20
        assertEquals(16, megabytes(2, many = 2))
        assertEquals("no more for one than a large screen shows", 32, megabytes(12, many = 1))
        assertEquals("on a phone with much of it", 32, megabytes(12, many = 4))
        assertEquals(10, megabytes(12, many = 12))
        assertEquals(2, megabytes(2, many = 12))
        assertTrue("none on the screen", pixelsEach(1L shl 31, many = 0) > 0)
    }

    @Test
    fun `a finger leads on far enough or fast enough, not back the way it came`() {
        fun turn(
            push: Float,
            speed: Float,
        ) = turnOf(push, speed, width = 900f, density = 2f)
        assertEquals("far", 1, turn(-400f, 0f))
        assertEquals(-1, turn(400f, 0f))
        assertEquals("not far", 0, turn(-200f, 0f))
        assertEquals("fast", 1, turn(-100f, -2000f))
        assertEquals(-1, turn(100f, 2000f))
        assertEquals("hardly moved", 0, turn(-10f, -2000f))
        assertEquals("far, but on the way back", 0, turn(-400f, 2000f))
        assertEquals(0, turn(400f, -2000f))
        assertEquals(0, turn(0f, 0f))
    }
}
