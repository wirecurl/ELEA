package elea.android.ui.photos.edit

import androidx.compose.ui.hapticfeedback.HapticFeedbackType.Companion.SegmentFrequentTick
import androidx.compose.ui.hapticfeedback.HapticFeedbackType.Companion.SegmentTick
import elea.engine.CurvePoint
import elea.engine.Setting
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class MarksTest {
    private val percent = Marks(-100.0..100.0, every = 5.0)

    @Test
    fun `a mark is felt when it is reached or passed, from either side`() {
        assertEquals(SegmentFrequentTick, percent.tick(4.0, 5.0))
        assertEquals(SegmentFrequentTick, percent.tick(6.0, 5.0))
        assertEquals(SegmentFrequentTick, percent.tick(9.0, 11.0))
        assertEquals(SegmentFrequentTick, percent.tick(-9.0, -11.0))
        assertNull("off again", percent.tick(5.0, 6.0))
        assertNull(percent.tick(-5.0, -4.0))
        assertNull(percent.tick(6.0, 9.0))
        assertNull(percent.tick(5.0, 5.0))
    }

    @Test
    fun `many marks at once are one, the stronger if that is among them`() {
        assertEquals(SegmentFrequentTick, percent.tick(3.0, 88.0))
        assertEquals(SegmentTick, percent.tick(-60.0, 60.0))
        assertEquals(SegmentTick, percent.tick(1.0, 0.0))
        assertEquals(SegmentTick, percent.tick(-1.0, 1.0))
        assertNull("off again", percent.tick(0.0, -4.0))
        assertEquals("only what lies on the way", SegmentFrequentTick, percent.tick(0.0, -7.0))
    }

    @Test
    fun `an end is felt once, when it is reached`() {
        assertEquals(SegmentTick, percent.tick(97.0, 100.0))
        assertEquals(SegmentTick, percent.tick(-40.0, -100.0))
        assertNull(percent.tick(100.0, 100.0))
        assertNull(percent.tick(100.0, 99.0))
    }

    @Test
    fun `what is neutral may lie anywhere`() {
        val blending = Marks(0.0..100.0, every = 5.0, neutral = 50.0)
        assertEquals(SegmentTick, blending.tick(49.0, 51.0))
        assertEquals("the end", SegmentTick, blending.tick(3.0, 0.0))
        assertEquals(SegmentFrequentTick, blending.tick(41.0, 40.0))
        val strength = Marks(0.0..100.0, every = 5.0, neutral = 100.0)
        assertEquals(SegmentTick, strength.tick(98.0, 100.0))
        assertNull(strength.tick(100.0, 98.0))
        val between = Marks(0.0..10.0, every = 5.0, neutral = 2.0)
        assertEquals(SegmentTick, between.tick(3.0, 1.0))
        assertNull(between.tick(2.0, 3.0))
    }

    @Test
    fun `steps that add up to a mark only by rounding are on it`() {
        val exposure = Setting.EXPOSURE.run { Amount(0.0, "", range, step) }
        val places = (-100..100).map { exposure.stepAt(it * 0.05f) }
        val felt = places.zipWithNext { from, to -> exposure.marks.tick(from, to) }
        assertEquals("every quarter of a stop", 38, felt.count { it == SegmentFrequentTick })
        assertEquals("the middle and the end", listOf(99, 199), felt.indices.filter { felt[it] == SegmentTick })
        val back = places.asReversed().zipWithNext { from, to -> exposure.marks.tick(from, to) }
        assertEquals(felt.dropLast(1), back.dropLast(1))
        val sums = Marks(0.0..10.0, every = 0.3)
        assertEquals("almost 0.3", SegmentFrequentTick, sums.tick(0.2, 0.1 + 0.2))
        assertNull("which it was on already", sums.tick(0.1 + 0.2, 0.3))
        assertNull(sums.tick(0.3, 0.1 + 0.2))
    }

    @Test
    fun `a degree on the ruler is one mark`() {
        val ruler = Marks(-45.0..45.0, every = 1.0)
        assertNull(ruler.tick(1.2, 1.8))
        assertEquals(SegmentFrequentTick, ruler.tick(1.8, 2.1))
        assertEquals(SegmentTick, ruler.tick(0.5, 0.0))
        assertEquals(SegmentTick, ruler.tick(44.9, 45.0))
    }

    @Test
    fun `a point of a curve is felt when it begins to touch what stops it`() {
        val free = Stop.of(CurvePoint(100.4, 50.4), CurvePoint(100.0, 50.0))
        assertEquals("only rounded", Stop(), free)
        val top = Stop.of(CurvePoint(100.0, 262.0), CurvePoint(100.0, 255.0))
        assertEquals(Stop(0, 1), top)
        assertTrue(top.isNewSince(free))
        val further = Stop.of(CurvePoint(100.0, 300.0), CurvePoint(100.0, 255.0))
        assertFalse("still", further.isNewSince(top))
        val corner = Stop.of(CurvePoint(90.0, 300.0), CurvePoint(96.0, 255.0))
        assertTrue("its neighbour too", corner.isNewSince(top))
        assertFalse("off one of them", top.isNewSince(corner))
        assertTrue("the other end at once", Stop(0, -1).isNewSince(top))
    }
}
