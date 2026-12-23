package elea.android.ui.household

import elea.store.ContributionRule
import org.junit.Assert.assertEquals
import org.junit.Test
import java.time.LocalDate

class ContributionRulesTest {
    private val camera = ContributionRule(cameraOnly = true)
    private val all = ContributionRule(cameraOnly = false)
    private val summer = ContributionRule(cameraOnly = true, LocalDate.of(2026, 6, 21))

    @Test
    fun `adds, changes and removes one rule and keeps the others in their order`() {
        assertEquals(listOf(camera), emptyList<ContributionRule>().with(0, camera))
        assertEquals(listOf(camera, all, summer), listOf(camera, all).with(2, summer))
        assertEquals(listOf(camera, summer), listOf(camera, all).with(1, summer))
        assertEquals(listOf(all), listOf(camera, all).with(0, null))
    }
}
