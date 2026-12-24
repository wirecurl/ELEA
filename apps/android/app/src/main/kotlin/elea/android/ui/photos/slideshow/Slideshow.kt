package elea.android.ui.photos.slideshow

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import elea.android.ui.photos.indexNear
import elea.store.Timeline
import kotlinx.coroutines.delay
import kotlin.time.Duration
import kotlin.time.TimeSource

/** What stands at an [index] of a [timeline]. */
internal class Slide(
    val timeline: Timeline,
    val index: Int,
) {
    val key: Long get() = timeline.key(index)
    val order: Long get() = timeline.order(index)
}

/**
 * Which photos and videos of a timeline show when: from the one at [from] on in the order of that, or only the [picked]
 * ones, and after the last over again from where it began. One shows once its picture [arrived]; those without one are
 * passed over. To be used from the main thread.
 */
@Stable
internal class Slideshow<P : Any>(
    timeline: Timeline,
    from: Int,
    private val picked: Set<Long>? = null,
) {
    private var timeline by mutableStateOf(timeline)

    /** The indexes of the picked ones; null for all. */
    private var chosen by mutableStateOf(chosenOf(timeline))
    private val start = Slide(timeline, from)

    /** The place among the slides of the one it is at, and which one that is. */
    private var place by mutableIntStateOf(0)
    private var goal by mutableStateOf(start)

    /** What came of the pictures of the slides that show or are next; null for one that cannot be had. */
    private val pictures = mutableStateMapOf<Long, P?>()
    private var forwards = true
    private var failures = 0

    /** How long the slide has shown so far. */
    private var spent = Duration.ZERO

    /** The one on the screen; null before the first is there. */
    var shown: Slide? by mutableStateOf(null)
        private set

    /** The one before, which lies below while the other fades in. */
    var under: Slide? by mutableStateOf(null)
        private set

    /** Counts what was shown: a slide may come again right after itself. */
    var turn by mutableIntStateOf(0)
        private set

    var isPaused by mutableStateOf(false)
    var isMuted by mutableStateOf(false)

    /** Whether it gave up, since so many in a row cannot be shown that something else must be wrong. */
    var isStuck by mutableStateOf(false)
        private set

    /** Counts how often the user had it try again. */
    var tries by mutableIntStateOf(0)
        private set

    init {
        place = placeOf(start)
    }

    private val size: Int get() = chosen?.size ?: timeline.size

    val isEmpty: Boolean get() = size == 0

    /** Whether the slide it is at is not there yet. */
    val isWaiting: Boolean get() = !isStuck && shown?.key != goal.key

    val canGoBack: Boolean get() = !isStuck && place > 0

    val canGoOn: Boolean get() = !isStuck && size > 1

    /** Whether the slide shows for the first time in this turn. */
    val isFresh: Boolean get() = spent == Duration.ZERO

    /** The index in the timeline of the slide it is at. */
    val index: Int get() = goal.index

    /** The slides whose pictures it wants: the one it is at first, then those after it. */
    val wanted: List<Slide>
        get() = if (isStuck) emptyList() else (place until minOf(size, place + 1 + AHEAD)).map(::slideAt)

    fun picture(slide: Slide): P? = pictures[slide.key]

    /** Goes on with a [timeline] in which something may have come or gone. */
    fun follow(timeline: Timeline) {
        if (timeline === this.timeline) return
        chosen = chosenOf(timeline)
        this.timeline = timeline
        if (isEmpty) return
        place = placeOf(goal)
        settle()
    }

    /** Tells of the [picture] of a [wanted] slide, null when there is none. */
    fun arrived(
        key: Long,
        picture: P?,
    ) {
        pictures[key] = picture
        settle()
    }

    fun next() {
        forwards = true
        go(following())
    }

    fun previous() {
        if (!canGoBack) return
        forwards = false
        go(place - 1)
    }

    fun retry() {
        failures = 0
        isStuck = false
        pictures.entries.removeAll { it.value == null }
        tries += 1
    }

    /** The one before is out of sight by now. */
    fun covered() {
        under = null
        prune()
    }

    /** Waits until the slide has shown for [time] in all, however often it was paused meanwhile. */
    suspend fun linger(time: Duration) {
        val (before, during) = spent to turn
        val started = TimeSource.Monotonic.markNow()
        try {
            delay(time - before)
        } finally {
            if (turn == during) spent = before + started.elapsedNow()
        }
    }

    private fun chosenOf(timeline: Timeline): IntArray? {
        val picked = picked ?: return null
        return (0 until timeline.size).filter { timeline.key(it) in picked }.toIntArray()
    }

    private fun slideAt(place: Int) = Slide(timeline, chosen?.get(place) ?: place)

    /** The place of [slide], or of what is there now that it is gone. */
    private fun placeOf(slide: Slide): Int {
        val index = timeline.indexNear(slide.key, slide.order) ?: return 0
        val chosen = chosen ?: return index
        return chosen.indexOfFirst { it >= index }.let { if (it < 0) chosen.lastIndex else it }
    }

    private fun following(): Int = if (place < size - 1) place + 1 else placeOf(start)

    private fun go(place: Int) {
        if (isEmpty || isStuck) return
        this.place = place
        failures = 0
        if (slideAt(place).key == shown?.key) turned()
        settle()
    }

    private fun turned() {
        spent = Duration.ZERO
        turn += 1
    }

    /** Shows the slide it is at if its picture is there, or else goes on past those without one. */
    private fun settle() {
        while (!isStuck) {
            goal = slideAt(place)
            if (goal.key == shown?.key) {
                // Nothing else could be shown.
                if (failures > 0) turned()
                failures = 0
                break
            }
            if (goal.key !in pictures) break
            if (pictures[goal.key] != null) {
                failures = 0
                under = shown
                shown = goal
                turned()
                break
            }
            failures += 1
            isStuck = failures >= minOf(MOST_FAILURES, size)
            // The way it was reached; before the first one there is nothing.
            forwards = forwards || place == 0
            if (!isStuck) place = if (forwards) following() else place - 1
        }
        prune()
    }

    /** A whole library of pictures does not fit into memory. */
    private fun prune() {
        val needed = (listOfNotNull(shown, under) + wanted).mapTo(HashSet()) { it.key }
        pictures.keys.retainAll(needed)
    }

    private companion object {
        /** So many pictures are loaded before their turn. */
        const val AHEAD = 2

        const val MOST_FAILURES = 3
    }
}
