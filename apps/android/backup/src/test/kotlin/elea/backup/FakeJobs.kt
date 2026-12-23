package elea.backup

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.update
import java.util.concurrent.CopyOnWriteArrayList

internal class FakeJobs : Jobs {
    val asked = MutableStateFlow<Map<Occasion, Wake>>(emptyMap())
    val scheduled = CopyOnWriteArrayList<Occasion>()
    val transfers = CopyOnWriteArrayList<Conditions>()
    var onSchedule: (Wake) -> Unit = {}

    override fun knows(wake: Wake) = asked.value[wake.occasion]?.conditions == wake.conditions

    override fun schedule(wake: Wake) {
        // Read first: a test that waits for [asked] sets it for what is asked for after that.
        val told = onSchedule
        scheduled += wake.occasion
        asked.update { it + (wake.occasion to wake) }
        told(wake)
    }

    override fun cancel(occasion: Occasion) = asked.update { it - occasion }

    override fun cancelTransfer() = transfers.clear()

    override fun transfer(conditions: Conditions) {
        transfers += conditions
    }
}
