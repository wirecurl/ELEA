package elea.android.ui.photos.comparison

import androidx.annotation.StringRes
import elea.android.R
import elea.android.ui.photos.Action
import elea.android.ui.photos.Offer
import elea.android.ui.photos.Picked
import elea.core.Comparison
import elea.store.Stack
import elea.store.Timeline

/** How the [picked] photos can be compared with each other; null for a single one and without any photo among them. */
internal fun comparisonOf(picked: Picked): Offer? {
    val photos = picked.photos - picked.videos
    return if (photos == 0 || picked.photos == 1) null else Offer(Action.COMPARE, obstacleFor(photos))
}

/** What keeps so many [photos] from being compared. */
@StringRes
internal fun obstacleFor(photos: Int): Int? =
    when {
        photos < Comparison.LEAST -> R.string.comparison_too_few
        photos > Comparison.MOST -> R.string.comparison_too_many
        else -> null
    }

/** The photos to compare in their order, and how many [videos] are left out. */
internal data class ToCompare(
    val keys: List<Long>,
    val videos: Int,
)

/** The photos of [timeline] with these [keys], of a stack all that [stackOf] knows. */
internal suspend fun toCompare(
    timeline: Timeline,
    keys: Set<Long>,
    stackOf: suspend (Long) -> Stack?,
): ToCompare {
    val photos = LinkedHashSet<Long>()
    var videos = 0
    for (index in 0 until timeline.size) {
        val key = timeline.key(index)
        if (key !in keys) continue
        val stack = if (timeline.photos(index) > 1) stackOf(key)?.photos else null
        val (all, indices) = if (stack == null) timeline to index..index else stack to (0 until stack.size)
        for (at in indices) if (all.isVideo(at)) videos += 1 else photos += all.key(at)
    }
    return ToCompare(photos.toList(), videos)
}
