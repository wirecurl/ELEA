package elea.android.ui.household

import android.graphics.Bitmap
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Badge
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.NoticeTrashRoute
import elea.android.ui.TrashRoute
import elea.android.ui.components.Page
import elea.android.ui.components.Progress
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.SwitchRow
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.CoverImage
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Messages
import elea.android.ui.photos.PhotosPage
import elea.android.ui.photos.Statement
import elea.android.ui.photos.rememberCovers
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.rememberPhotos
import elea.android.ui.photos.rememberPhotosState
import elea.android.ui.photos.wantCovers
import elea.store.Change
import elea.store.Library
import elea.store.Notice
import elea.store.Problem
import elea.store.TimelineView
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

/** How many notices ask for attention. They are about the shared library, so only its members see them. */
@Composable
internal fun rememberUnseen(library: Library): State<Int> =
    remember(library) {
        library.household.notices.combine(library.hasSharedLibrary) { notices, isMember ->
            if (isMember) notices?.unseen ?: 0 else 0
        }
    }.collectAsStateWithLifecycle(0)

private val PreviewSize = 64.dp

/** What others did to the user's photos in the shared library, and whether the user wants to know. */
@Composable
internal fun NoticesPage(
    library: Library,
    nav: Nav,
) {
    val household = library.household
    val notices by household.notices.collectAsStateWithLifecycle(null)
    val status by library.status.collectAsStateWithLifecycle()
    val dealings = viewModel { Dealings<Unit>() }
    val covers = rememberCovers(library)
    val labels = rememberLabels()
    val list = rememberLazyListState()
    val messages = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val pixels = with(LocalDensity.current) { PreviewSize.roundToPx() }
    Outcomes(dealings, messages)
    LaunchedEffect(covers, notices, pixels) {
        covers.wantCovers(notices?.entries.orEmpty().flatMap { it.previews }, pixels)
    }
    LaunchedEffect(covers, status.problem) { if (status.problem == null) covers.retry() }

    val shown = notices
    Box(Modifier.fillMaxSize()) {
        Page(stringResource(R.string.notices), list.pageScroll(), onBack = nav::back) { covered ->
            Rows(list, covered, isOffline = status.problem == Problem.OFFLINE) {
                if (shown == null) {
                    if (status.problem == null) {
                        item { Box(Modifier.fillMaxWidth(), Alignment.Center) { Progress() } }
                    }
                    return@Rows
                }
                if (shown.entries.isEmpty()) item { Paragraph(stringResource(R.string.notices_empty)) }
                items(shown.entries, { it.id }) { notice ->
                    NoticeCard(
                        notice,
                        covers,
                        labels,
                        onRestore = {
                            val count = notice.inTrash.size
                            scope.launch {
                                if (!library.change(Change.RESTORE, notice.inTrash.toLongArray())) return@launch
                                messages.showSnackbar(labels.count(R.plurals.notice_restored, count))
                            }
                        },
                        onShow = { nav.open(NoticeTrashRoute(notice.id)) },
                        onSeen = { dealings.send { household.markSeen(notice.id) } },
                        Modifier.animateItem(),
                    )
                }
                item {
                    RowGroup(label = stringResource(R.string.notices_setting)) {
                        SwitchRow(
                            stringResource(R.string.notices_trashed),
                            shown.enabled,
                            summary = stringResource(R.string.notices_trashed_text),
                        ) { dealings.send { household.setNoticesEnabled(it) } }
                    }
                }
            }
        }
        Messages(library, messages, Modifier.align(Alignment.BottomCenter).safeDrawingPadding())
    }
}

@Composable
private fun NoticeCard(
    notice: Notice,
    covers: ImageLoader<Bitmap>,
    labels: Labels,
    onRestore: () -> Unit,
    onShow: () -> Unit,
    onSeen: () -> Unit,
    modifier: Modifier = Modifier,
) {
    Readable(modifier) {
        Surface(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp),
            shape = MaterialTheme.shapes.extraLarge,
            color = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            Column(Modifier.padding(20.dp), Arrangement.spacedBy(12.dp)) {
                // Read out as one.
                Column(Modifier.semantics(mergeDescendants = true) { heading() }, Arrangement.spacedBy(4.dp)) {
                    if (!notice.isSeen) Badge { Text(stringResource(R.string.notice_new)) }
                    Text(noticeText(notice, labels), style = MaterialTheme.typography.titleMedium)
                    Text(
                        listOfNotNull(
                            labels.momentHere(notice.updatedAt),
                            outcome(R.string.notice_in_trash, notice.inTrash.size, labels),
                            outcome(R.string.notice_deleted, notice.deleted, labels),
                        ).joinToString(" · "),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
                if (notice.previews.isNotEmpty()) {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        notice.previews.forEach {
                            val tile = Modifier.weight(1f, fill = false).size(PreviewSize)
                            CoverImage(it, covers, tile.clip(MaterialTheme.shapes.medium))
                        }
                    }
                }
                FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (notice.inTrash.isNotEmpty()) {
                        Button(onRestore) { Text(stringResource(R.string.action_restore)) }
                        OutlinedButton(onShow) { Text(stringResource(R.string.notice_show)) }
                    }
                    if (!notice.isSeen) TextButton(onSeen) { Text(stringResource(R.string.notice_mark_seen)) }
                }
            }
        }
    }
}

/** Who put how many photos in the trash. In German the verb goes by the people, the rest by the photos. */
@Composable
private fun noticeText(
    notice: Notice,
    labels: Labels,
): String {
    val text = if (notice.trashedBy.size == 1) R.plurals.notice_trashed_by_one else R.plurals.notice_trashed_by_many
    return labels.count(text, notice.count, labels.list(notice.trashedBy))
}

/** How many of a notice's photos came to this; null when none did. */
@Composable
private fun outcome(
    text: Int,
    count: Int,
    labels: Labels,
): String? = if (count == 0) null else stringResource(text, labels.number(count))

/** The trash with only what the [notice] with this id tells of. */
@Composable
internal fun NoticeTrashPage(
    library: Library,
    notice: String,
    nav: Nav,
) {
    val photos = rememberPhotos(library, TimelineView.TRASH, notice = notice)
    val state = rememberPhotosState()
    // Told anew only with the server when the app was started on this page.
    val known by library.household.notices.collectAsStateWithLifecycle(null)
    val nothing: (@Composable (PaddingValues) -> Unit)? =
        if (photos.timeline?.size == 0) {
            { covered ->
                Statement(
                    R.drawable.lucide_trash,
                    if (known == null) R.string.sync_offline else R.string.notice_empty_title,
                    if (known == null) R.string.household_offline else R.string.notice_empty_text,
                    state.empty,
                    covered,
                )
            }
        } else {
            null
        }
    PhotosPage(
        photos,
        stringResource(R.string.trash),
        state,
        nav::back,
        header = {
            Column(
                Modifier
                    .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
                    .padding(start = 20.dp, end = 20.dp, bottom = 12.dp),
            ) {
                Text(
                    stringResource(R.string.notice_filter),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                )
                OutlinedButton({
                    nav.open(TrashRoute)
                }, Modifier.padding(top = 4.dp)) { Text(stringResource(R.string.notice_show_all)) }
            }
        },
        instead = nothing,
    )
}
