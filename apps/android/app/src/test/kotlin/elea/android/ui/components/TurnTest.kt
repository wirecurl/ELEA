package elea.android.ui.components

import org.junit.Assert.assertEquals
import org.junit.Test

class TurnTest {
    private fun backs(vararg degrees: Int): List<Int> {
        val turn = Turn()
        return degrees.filter(turn::isBack)
    }

    @Test
    fun `a phone is turned back once it was held across, either way round`() {
        assertEquals(listOf(10), backs(0, 45, 88, 45, 10))
        assertEquals(listOf(350), backs(0, 300, 270, 310, 350))
    }

    @Test
    fun `one that was upright all the time is not`() {
        assertEquals(emptyList<Int>(), backs(0, 5, 355, 20, 50, 0))
    }

    @Test
    fun `lying flat, on its head or askew it is not upright`() {
        assertEquals(emptyList<Int>(), backs(90, -1, 180, 45, 315, -1))
    }
}
