package elea.android.ui.photos.comparison

import androidx.annotation.StringRes
import elea.android.R
import elea.android.ui.photos.Action
import elea.android.ui.photos.Offer
import elea.android.ui.photos.Picked
import elea.core.ApiException
import elea.core.Comparison
import elea.store.Stack
import elea.store.Timeline

/**
 * How the [picked] photos can be compared: with each other, or a single one with similar ones that the server finds. Null
 * without any photo among them, and for a single one that the server does not know of the user's libraries.
 */
internal fun comparisonOf(picked: Picked): Offer? {
    val photos = picked.photos - picked.videos
    return when {
        photos == 0 -> {
            null
        }

        picked.photos == 1 && picked.onlyInAlbum > 0 -> {
            null
        }

        picked.photos == 1 && picked.onlyOnPhone > 0 -> {
            Offer(Action.COMPARE_NEARBY, R.string.comparison_nearby_not_backed_up)
        }

        picked.photos == 1 -> {
            Offer(Action.COMPARE_NEARBY)
        }

        else -> {
            Offer(Action.COMPARE, obstacleFor(photos))
        }
    }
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

/** What came of looking for photos similar to one. */
internal sealed interface Nearby {
    class Found(
        val keys: List<Long>,
    ) : Nearby

    /** There is nothing to compare, for the reason [text] tells. */
    class Nothing(
        @StringRes val text: Int,
    ) : Nearby
}

/** What comes of asking the server by [find] for a photo and those similar to it. */
internal suspend fun nearbyOf(find: suspend () -> List<Long>?): Nearby =
    try {
        val found = find()
        when {
            found == null -> Nearby.Nothing(R.string.comparison_nearby_outdated)
            found.size < Comparison.LEAST -> Nearby.Nothing(R.string.comparison_nearby_none)
            else -> Nearby.Found(found)
        }
    } catch (e: ApiException) {
        val isOffline = e is ApiException.Unreachable
        Nearby.Nothing(if (isOffline) R.string.comparison_nearby_offline else R.string.comparison_nearby_failed)
    }
