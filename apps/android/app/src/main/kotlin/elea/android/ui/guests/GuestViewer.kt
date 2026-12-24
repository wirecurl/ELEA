package elea.android.ui.guests

import android.graphics.Bitmap
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBarsIgnoringVisibility
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.IconAction
import elea.android.ui.components.SystemBars
import elea.android.ui.photos.FloatingBar
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Pill
import elea.android.ui.photos.Placeholders
import elea.android.ui.photos.formatDuration
import elea.android.ui.photos.viewer.BackCloses
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.Note
import elea.android.ui.photos.viewer.PhotoPager
import elea.android.ui.photos.viewer.ViewerState
import elea.android.ui.photos.viewer.Zoom
import elea.android.ui.photos.viewer.drawPhoto
import elea.android.ui.photos.viewer.measures
import elea.android.ui.photos.viewer.photoGestures
import elea.store.GuestFile
import elea.store.GuestFileState
import elea.store.GuestFilter
import kotlinx.coroutines.launch

/**
 * One file of the [shelf] over the grid it came out of, and those next to it when it is swiped. Once it is decided
 * about, the next one takes its place. Of a video it shows the picture alone: the file is a stranger's, and until it is
 * accepted there is no version of it that the server made.
 */
@Composable
internal fun GuestViewer(
    state: ViewerState,
    shelf: GuestShelf,
    desk: GuestDesk,
    filter: GuestFilter,
    placeholders: Placeholders,
    labels: Labels,
    online: Boolean,
    canDecide: Boolean,
    /** Where the tile of a file is on the screen; null when it is not there. */
    tile: (Int) -> Rect?,
    /** Another one is shown. */
    onTurn: (Int) -> Unit,
    onDecide: (GuestDecision, GuestFile) -> Unit,
) {
    val timeline = shelf.timeline
    val index = state.indexIn(timeline)
    // There is nothing left to decide about.
    if (index == null) return LaunchedEffect(state) { state.close() }

    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val pager = rememberPagerState(index) { timeline.size }
    val turned by rememberUpdatedState(onTurn)
    SideEffect { state.aspect = timeline.ratio(index) }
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
    BackCloses(state)

    val stand = { page: Int -> desk.images.arrivals.let { _ -> desk.images[timeline.key(page)] } }
    Box(Modifier.fillMaxSize().measures(state)) {
        PhotoPager(
            state,
            timeline,
            pager,
            tile = { tile(index) },
            glowOf = { placeholders.orBlurred(timeline, it, stand(it)) },
        ) { page ->
            val isCurrent = page == index
            val file = shelf.files[page]
            key(file.id) {
                GuestPage(
                    state,
                    file,
                    timeline.ratio(page),
                    desk,
                    labels,
                    online,
                    isCurrent,
                    stand = { stand(page) ?: placeholders[timeline, page] },
                    // Those next to it would come into view when it shrinks.
                    Modifier
                        .drawWithContent { if (isCurrent || state.turns) drawContent() }
                        .photoGestures(
                            state,
                            scope,
                            zooms = file.state == GuestFileState.READY && !file.isVideo,
                            holdable = null,
                            haptics,
                        ) { pager.currentPageOffsetFraction != 0f },
                )
            }
        }
        val file = shelf.files[index]
        GuestBars(state, file, filter, online, canDecide, onClose = { scope.launch { state.close() } }) {
            onDecide(it, file)
        }
    }
}

@Composable
private fun GuestPage(
    state: ViewerState,
    file: GuestFile,
    ratio: Float,
    desk: GuestDesk,
    labels: Labels,
    online: Boolean,
    isCurrent: Boolean,
    stand: () -> Bitmap?,
    modifier: Modifier,
) {
    val preview by rememberPreview(desk, file, online)
    val place = { if (isCurrent) state.place() else Frame(state.room.width, state.room.height, ratio).place(Zoom()) }
    val name = file.name(LocalResources.current, labels)
    val toggles = stringResource(R.string.viewer_toggle_controls)
    Box(
        modifier.fillMaxSize().semantics {
            contentDescription = name
            role = Role.Image
            onClick(toggles) {
                state.controls = !state.controls
                true
            }
        },
        Alignment.Center,
    ) {
        Spacer(Modifier.fillMaxSize().drawPhoto(place) { preview ?: stand() })
        when (file.state) {
            GuestFileState.CHECKING -> {
                Note(stringResource(R.string.guests_accept_checking))
            }

            GuestFileState.UNREADABLE -> {
                Note(stringResource(R.string.guests_accept_unreadable))
            }

            GuestFileState.READY -> {}
        }
    }
}

/** The large picture of a file once it is there; tried again when the server is back. */
@Composable
private fun rememberPreview(
    desk: GuestDesk,
    file: GuestFile,
    online: Boolean,
): State<Bitmap?> =
    produceState(null, desk, file.id, file.state, online) {
        if (file.state == GuestFileState.READY && value == null) value = desk.preview(file)
    }

/** The bars over a [file]: who sent it and where it goes, and what to decide. A tap on the photo hides them. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun BoxScope.GuestBars(
    state: ViewerState,
    file: GuestFile,
    filter: GuestFilter,
    online: Boolean,
    canDecide: Boolean,
    onClose: () -> Unit,
    onDecide: (GuestDecision) -> Unit,
) {
    val resources = LocalResources.current
    // The room the system's bars take when they show, so that these stay in place while those go.
    val insets = WindowInsets.systemBarsIgnoringVisibility.union(WindowInsets.displayCutout)
    val floating = Modifier.windowInsetsPadding(insets).padding(12.dp).widthIn(max = 480.dp)
    SystemBars(state.controls || state.closing)
    AnimatedVisibility(state.showsBars, Modifier.align(Alignment.TopCenter), enter = fadeIn(), exit = fadeOut()) {
        Column(floating, Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
            FloatingBar {
                IconAction(R.drawable.lucide_x, stringResource(R.string.viewer_close), onClick = onClose)
                Column(Modifier.weight(1f).padding(end = 16.dp)) {
                    Text(
                        stringResource(R.string.guests_named, file.batch.guest),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.titleSmall,
                    )
                    Text(
                        file.batch.about(resources),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            }
            Pill(file.duplicateText(resources))
        }
    }
    AnimatedVisibility(state.showsBars, Modifier.align(Alignment.BottomCenter), enter = fadeIn(), exit = fadeOut()) {
        Column(
            floating.onSizeChanged { state.barsHeight = it.height },
            Arrangement.spacedBy(8.dp),
            Alignment.CenterHorizontally,
        ) {
            if (!online) {
                BarNote(stringResource(R.string.household_offline))
            } else if (file.isVideo) {
                val length = file.durationMs?.let(::formatDuration)
                BarNote(listOfNotNull(length, stringResource(R.string.guests_video_later)).joinToString(" · "))
            }
            FloatingBar {
                Decisions(filter, canDecide, canAccept = file.state == GuestFileState.READY, onDecide)
            }
        }
    }
}
