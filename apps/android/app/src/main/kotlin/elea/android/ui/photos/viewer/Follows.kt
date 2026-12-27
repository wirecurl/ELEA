package elea.android.ui.photos.viewer

import androidx.compose.foundation.pager.PagerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import elea.store.Timeline

/** Keeps the [pager] and the viewer's [state] at the same photo of [timeline], and tells when that is another one. */
@Composable
internal fun Follows(
    state: ViewerState,
    timeline: Timeline,
    pager: PagerState,
    onTurn: (Int) -> Unit,
) {
    val turned by rememberUpdatedState(onTurn)
    LaunchedEffect(pager, timeline) {
        state.indexIn(timeline)?.let { if (it != pager.currentPage) pager.requestScrollToPage(it) }
        snapshotFlow { pager.currentPage }.collect { page ->
            if (page >= timeline.size) return@collect
            val key = timeline.key(page)
            if (key == state.entry) return@collect state.follow(timeline, key, key)
            state.turnTo(timeline, page)
            turned(page)
        }
    }
}
