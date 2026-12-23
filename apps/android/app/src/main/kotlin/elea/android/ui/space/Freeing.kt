package elea.android.ui.space

import android.content.Context
import android.graphics.Bitmap
import android.os.Build
import androidx.annotation.ChecksSdkIntAtLeast
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import elea.android.ui.photos.GridState
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.Selection
import elea.android.ui.photos.thumbnails
import elea.media.MediaStoreIndex
import elea.store.Library
import elea.store.Spares
import elea.store.Timeline
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/**
 * Android 10 has no way for an app to remove a photo because the user said so: it forgets the file and leaves it where
 * it is.
 */
@ChecksSdkIntAtLeast(api = Build.VERSION_CODES.R)
internal val canFreeSpace = Build.VERSION.SDK_INT >= Build.VERSION_CODES.R

/** What the phone can spare, null until that is known, and its images: what outlasts a rotation. */
@Stable
internal class Offered(
    context: Context,
    library: Library,
) : RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    val media = MediaStoreIndex(context)
    val images: ImageLoader<Bitmap> = thumbnails(context, library, work)
    var spares: Spares? by mutableStateOf(null)
        private set
    private val all = library.space.spares(media)

    override fun onRetained() {
        work.launch { all.collect { spares = it } }
    }

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

@Composable
internal fun rememberOffered(library: Library): Offered {
    val context = LocalContext.current.applicationContext
    return retain(library) { Offered(context, library) }
}

/** What of the offered may go: all but what the user [left out][leftOut], also when it is offered again later. */
@Stable
internal class Picks(
    private var leftOut: Set<Long> = emptySet(),
) {
    val grid = GridState()
    val selection = Selection()
    private var shown: Set<Long> = emptySet()

    suspend fun show(timeline: Timeline) =
        grid.show(timeline) {
            leftOut = leftOut()
            shown = (0 until timeline.size).mapTo(HashSet(), timeline::key)
            if (ALL in leftOut) leftOut = shown
            selection.replace(shown - leftOut)
        }

    private fun leftOut(): Set<Long> = selection.keys.let { picked -> leftOut - picked + (shown - picked) }

    companion object {
        /** More would not fit into what Android keeps for an app that it ends. */
        private const val SAVED = 5_000

        /** Stands for every key: rather nothing is picked than what was left out. */
        private const val ALL = Long.MIN_VALUE

        val Saver: Saver<Picks, LongArray> =
            Saver(
                save = { picks -> picks.leftOut().takeIf { it.size <= SAVED }?.toLongArray() ?: longArrayOf(ALL) },
                restore = { Picks(it.toSet()) },
            )
    }
}

@Composable
internal fun rememberPicks(offered: Offered): Picks {
    val picks = rememberSaveable(saver = Picks.Saver) { Picks() }
    val timeline = offered.spares?.timeline
    LaunchedEffect(picks, timeline) { timeline?.let { picks.show(it) } }
    return picks
}
