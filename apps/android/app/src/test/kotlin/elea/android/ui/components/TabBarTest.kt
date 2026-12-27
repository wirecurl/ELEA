package elea.android.ui.components

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class TabBarTest {
    /** The second tab is the open one and wider; there are gaps between them. */
    private val spans = listOf(0f..48f, 50f..150f, 152f..200f)

    @Test
    fun `finds the tab under the finger, up to its edges`() {
        assertEquals(0, nearest(48f, spans))
        assertEquals(1, nearest(50f, spans))
        assertEquals(1, nearest(149f, spans))
        assertEquals(2, nearest(152f, spans))
    }

    @Test
    fun `a gap belongs to the closer tab`() {
        assertEquals(0, nearest(48.5f, spans))
        assertEquals(1, nearest(49.5f, spans))
    }

    @Test
    fun `beyond the ends the outer tabs stay chosen`() {
        assertEquals(0, nearest(-500f, spans))
        assertEquals(2, nearest(900f, spans))
    }

    @Test
    fun `finds tabs that run from right to left`() = assertEquals(0, nearest(190f, spans.reversed()))

    @Test
    fun `finds nothing without tabs`() = assertNull(nearest(10f, emptyList()))

    @Test
    fun `tabs give up their names and gaps before they get smaller, and then scroll`() {
        assertEquals("seven on a phone that is 412 wide", TabRoom.TIGHT, tabRoomIn(396.dp, 7))
        assertEquals("and on one of 360", TabRoom.TIGHT, tabRoomIn(344.dp, 7))
        assertEquals(TabRoom.NONE, tabRoomIn(343.dp, 7))
        assertEquals(TabRoom.AMPLE, tabRoomIn(500.dp, 7))
        assertEquals("those of the app on one of 360", TabRoom.AMPLE, tabRoomIn(336.dp, 4))
        assertEquals(356.dp, railHeightOf(7))
    }
}
