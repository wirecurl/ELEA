package elea.android.ui.photos

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.setValue
import elea.store.Timeline

/** The photos picked in a timeline, by their keys, so that they stay picked when others come or go. */
@Stable
internal class Selection(
    keys: Set<Long> = emptySet(),
) {
    private var picked by mutableStateOf(keys)
    private var sweep: Sweep? by mutableStateOf(null)

    /** A finger that goes over tiles and does the same to all of them: from the index [from] to [to]. */
    private data class Sweep(
        val timeline: Timeline,
        val from: Int,
        val to: Int,
        val picks: Boolean,
    ) {
        val range: IntRange get() = minOf(from, to)..maxOf(from, to)
    }

    /** What is picked, with what a finger just goes over. */
    val keys: Set<Long>
        get() {
            val sweep = sweep ?: return picked
            val swept = sweep.range.map(sweep.timeline::key)
            return if (sweep.picks) picked + swept else picked - swept.toSet()
        }

    val isEmpty: Boolean get() = picked.isEmpty() && sweep == null

    fun contains(
        timeline: Timeline,
        index: Int,
    ): Boolean {
        val sweep = sweep
        if (sweep != null && sweep.timeline === timeline && index in sweep.range) return sweep.picks
        return timeline.key(index) in picked
    }

    fun toggle(key: Long) {
        picked = if (key in picked) picked - key else picked + key
    }

    /** Picks all of a range, or drops it when all of it is picked. */
    fun toggle(
        timeline: Timeline,
        range: IntRange,
    ) {
        val keys = range.mapTo(HashSet(), timeline::key)
        picked = if (picked.containsAll(keys)) picked - keys else picked + keys
    }

    /** Begins at a tile with what tapping it would do. */
    fun beginSweep(
        timeline: Timeline,
        index: Int,
    ) {
        sweep = Sweep(timeline, index, index, picks = timeline.key(index) !in picked)
    }

    /** Goes on to another tile; says whether that changed anything. */
    fun sweepTo(
        timeline: Timeline,
        index: Int,
    ): Boolean {
        val sweep = sweep ?: return false
        // The photos moved below the finger; what it went over so far is settled.
        if (sweep.timeline !== timeline) {
            endSweep()
            this.sweep = Sweep(timeline, index, index, sweep.picks)
            return true
        }
        if (sweep.to == index) return false
        this.sweep = sweep.copy(to = index)
        return true
    }

    fun endSweep() {
        picked = keys
        sweep = null
    }

    fun replace(keys: Set<Long>) {
        picked = keys
    }

    fun clear() {
        picked = emptySet()
        sweep = null
    }

    /** Drops what is no longer in the timeline, unless it is there with another key, one of the [successors]. */
    fun retain(
        timeline: Timeline,
        successors: Map<Long, Long> = emptyMap(),
    ) {
        if (picked.isEmpty()) return
        if (successors.isNotEmpty()) picked = picked.mapTo(HashSet()) { successors[it] ?: it }
        val left = HashSet<Long>()
        for (index in 0 until timeline.size) {
            val key = timeline.key(index)
            if (key in picked) left += key
        }
        if (left.size != picked.size) picked = left
    }

    companion object {
        /** More would not fit into what Android keeps for an app that it ends. */
        private const val SAVED = 5_000

        val Saver: Saver<Selection, LongArray> =
            Saver(
                save = { selection -> selection.keys.takeIf { it.size <= SAVED }?.toLongArray() },
                restore = { Selection(it.toSet()) },
            )
    }
}
