package elea.android.ui.photos.trim

import elea.core.VideoTrim
import elea.store.TrimEntry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TrimStripTest {
    /** Handles of 20 beside a strip of 1000 for ten seconds. */
    private val scale = Scale(left = 20f, wide = 1000f, wholeMs = 10_000)

    private fun gripAt(
        x: Float,
        start: Long = 2_000,
        end: Long = 6_000,
    ) = scale.gripAt(x, start, end, handle = 20f, reach = 24f)

    @Test
    fun `knows where in the video a finger is`() {
        assertEquals(20f, scale.xOf(0), 0f)
        assertEquals(1020f, scale.xOf(10_000), 0f)
        assertEquals(5_000, scale.msAt(520f))
        assertEquals("beside it", listOf(0L, 10_000L), listOf(scale.msAt(3f), scale.msAt(1039f)))
    }

    @Test
    fun `a finger takes the handle it is on, and else the place`() {
        assertEquals(Edge.START, gripAt(210f).edge)
        assertEquals(Edge.END, gripAt(630f).edge)
        assertNull(gripAt(400f).edge)
        assertNull(gripAt(100f).edge)
        assertEquals("the edge does not jump to the finger", -8f, gripAt(212f).beside)
    }

    @Test
    fun `of two handles close to each other a finger takes the nearer`() {
        assertEquals(Edge.START, gripAt(215f, 2_000, 2_010).edge)
        assertEquals(Edge.END, gripAt(226f, 2_000, 2_010).edge)
    }

    @Test
    fun `a finger feels fewer marks on a longer video`() {
        assertEquals(listOf(1_000L, 10_000L, 60_000L), listOf(60_000L, 60_001L, 3_600_000L).map(::marksOf))
    }

    @Test
    fun `pictures are from the middle of their share of the video`() {
        assertEquals(listOf(1_250L, 3_750L, 6_250L, 8_750L), timesOf(4, 10_000))
        assertEquals(listOf(50L), timesOf(1, 100))
    }

    @Test
    fun `the history has the newest first and the whole last, and marks what shows`() {
        val part = VideoTrim(1_000, 5_000)
        val entries =
            listOf(
                TrimEntry(1, "trimmed", createdAt = 1, trim = part),
                TrimEntry(2, "reset", createdAt = 2),
                TrimEntry(3, "trimmed", createdAt = 3, trim = part),
            )
        val versions = versionsOf(entries, part, 10_000)
        assertEquals(listOf(3L, 2L, 1L, null), versions.map { it.entry?.id })
        assertEquals(VideoTrim(0, 10_000), versions[1].part)
        assertEquals("the same part only once", listOf(3L), versions.filter { it.isCurrent }.map { it.entry?.id })
        assertEquals(emptyList<Long>(), versionsOf(entries, VideoTrim(0, 3_000), 10_000).filter { it.isCurrent })
        assertEquals(listOf(true), versionsOf(emptyList(), VideoTrim(0, 10_000), 10_000).map { it.isCurrent })
    }
}
