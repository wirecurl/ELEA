package elea.android.ui.photos.comparison

import android.content.res.Resources
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.saveable.Saver
import elea.android.R
import elea.android.ui.photos.Labels
import elea.android.ui.photos.PhotoSource
import elea.android.ui.photos.PhotosState
import elea.android.ui.photos.offer
import elea.core.Comparison
import elea.store.Change
import elea.store.Timeline
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.serialization.json.Json

/** Keeps a comparison when the process ends. */
internal val ComparisonSaver: Saver<Comparison?, String> =
    Saver(
        save = { comparison -> comparison?.let { Json.encodeToString(it) } },
        restore = { Json.decodeFromString<Comparison>(it) },
    )

/** Starts and ends the comparisons of a page with [photos], whose [state] has the one that is open. */
internal class Comparisons(
    private val state: PhotosState,
    private val photos: PhotoSource,
    private val messages: SnackbarHostState,
    private val labels: Labels,
    private val resources: Resources,
    private val scope: CoroutineScope,
) : ComparisonActions {
    private val library get() = photos.library

    /** Compares the photos of [timeline] with these [keys], and says when videos among them are left out. */
    fun start(
        timeline: Timeline,
        keys: Set<Long>,
    ) {
        scope.launch {
            val (compared, videos) = toCompare(timeline, keys) { photos.stack(it).first() }
            // A stack may have changed since the menu told how many there are.
            val obstacle = obstacleFor(compared.size)
            if (obstacle != null) return@launch say(resources.getString(obstacle))
            state.comparison = Comparison.of(compared)
            if (videos > 0) say(labels.count(R.plurals.comparison_videos, videos))
        }
    }

    /** Compares the photo with this [key] with those the server finds around it. */
    fun startNearby(key: Long) {
        val (open, picked) = state.viewer.key to state.selection.keys
        scope.launch {
            val nearby = nearbyOf { library.nearby(key) }
            // The user has gone on to something else meanwhile.
            if (state.viewer.key != open || state.selection.keys != picked) return@launch
            when (nearby) {
                is Nearby.Found -> state.comparison = Comparison.of(nearby.keys, from = key)
                is Nearby.Nothing -> say(resources.getString(nearby.text))
            }
        }
    }

    override fun change(next: (Comparison) -> Comparison) {
        state.comparison = state.comparison?.let(next)
    }

    override fun tellGone(many: Int) {
        scope.launch { say(labels.count(R.plurals.comparison_gone, many)) }
    }

    override fun trash(keys: LongArray) {
        scope.launch {
            if (!library.change(Change.TRASH, keys)) return@launch
            finish()
            val text = labels.count(R.plurals.comparison_trashed, keys.size)
            if (!messages.offer(text, resources.getString(R.string.undo))) return@launch
            if (library.change(Change.RESTORE, keys)) say(labels.count(R.plurals.comparison_restored, keys.size))
        }
    }

    override fun finish() {
        close()
        state.selection.clear()
    }

    override fun close() {
        state.comparison = null
    }

    private suspend fun say(text: String) {
        messages.currentSnackbarData?.dismiss()
        messages.showSnackbar(text)
    }
}
