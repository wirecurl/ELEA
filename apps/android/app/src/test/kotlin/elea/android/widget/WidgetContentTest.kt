package elea.android.widget

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.LocalDateTime
import java.time.ZoneId

class WidgetContentTest {
    private val phone = PictureSize(1080, 2400)

    private fun next(
        now: String,
        zone: String,
    ) = nextDay(LocalDateTime.parse(now).atZone(ZoneId.of(zone))).toLocalDateTime().toString()

    @Test
    fun `the next day begins at midnight`() {
        assertEquals("2026-12-25T00:00", next("2026-12-24T23:59:59", "Europe/Berlin"))
        assertEquals("2026-12-25T00:00", next("2026-12-24T00:00", "Europe/Berlin"))
        assertEquals("2024-02-29T00:00", next("2024-02-28T12:00", "Europe/Berlin"))
        assertEquals("2027-01-01T00:00", next("2026-12-31T12:00", "Europe/Berlin"))
    }

    @Test
    fun `or when there is no midnight, right after it`() =
        assertEquals("2026-04-24T01:00", next("2026-04-23T12:00", "Africa/Cairo"))

    @Test
    fun `pictures are as large as the widget while there is room`() {
        val widget = PictureSize(1000, 800)
        assertEquals(widget, pictureSize(widget, phone, count = 1))
        assertEquals(widget, pictureSize(widget, phone, count = 3))
    }

    @Test
    fun `all pictures together stay within what Android allows`() {
        val allowed = 1.5 * phone.width * phone.height
        for (count in 1..6) {
            for (widget in listOf(PictureSize(1080, 2400), PictureSize(2400, 1080), PictureSize(3000, 3000))) {
                val size = pictureSize(widget, phone, count)
                assertTrue(size.width.toDouble() * size.height * count < allowed)
                assertEquals(
                    widget.width / widget.height.toDouble(),
                    size.width / size.height.toDouble(),
                    0.01,
                )
            }
        }
    }

    @Test
    fun `a widget without any extent still has a picture`() =
        assertEquals(PictureSize(1, 1), pictureSize(PictureSize(1, 1), phone, count = 6))
}
