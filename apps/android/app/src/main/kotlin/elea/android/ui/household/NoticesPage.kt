package elea.android.ui.household

import android.graphics.Bitmap
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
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
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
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
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.AlbumRoute
import elea.android.ui.GuestsRoute
import elea.android.ui.Nav
import elea.android.ui.NoticeTrashRoute
import elea.android.ui.TrashRoute
import elea.android.ui.components.IconAction
import elea.android.ui.components.Page
import elea.android.ui.components.Progress
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.SwitchRow
import elea.android.ui.components.TellingLine
import elea.android.ui.components.pageScroll
import elea.android.ui.guests.withinSentence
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
import elea.store.AlbumNotice
import elea.store.Change
import elea.store.GuestNotice
import elea.store.Library
import elea.store.Notice
import elea.store.Notices
import elea.store.Problem
import elea.store.TimelineView
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.launch

/** How many notices ask for attention. Those about the trash are for members of the shared library alone. */
@Composable
internal fun rememberUnseen(library: Library): State<Int> =
    remember(library) {
        library.household.notices.combine(library.hasSharedLibrary) { notices, isMember ->
            notices?.let { if (isMember) it.unseen else it.copy(entries = emptyList()).unseen } ?: 0
        }
    }.collectAsStateWithLifecycle(0)

private val PreviewSize = 64.dp

/** The albums others shared with the user, what guests sent, what others did to the user's photos in the shared library, and whether the
 * user wants to know of that. */
@Composable
internal fun NoticesPage(
    library: Library,
    nav: Nav,
) {
    val household = library.household
    val notices by household.notices.collectAsStateWithLifecycle(null)
    val isMember by library.hasSharedLibrary.collectAsStateWithLifecycle(false)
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
                val told = told(shown, isMember)
                if (told.isEmpty()) {
                    item { Paragraph(stringResource(if (isMember) R.string.notices_empty else R.string.notices_none)) }
                }
                items(told, Told::id) {
                    when (it) {
                        is Told.OfAlbum -> {
                            val notice = it.notice
                            val seen = { dealings.send { household.markSeen(notice.id) } }
                            AlbumNoticeCard(
                                notice,
                                labels,
                                onOpen = {
                                    if (!notice.isSeen) seen()
                                    nav.open(AlbumRoute(notice.album))
                                },
                                onSeen = seen,
                                Modifier.animateItem(),
                            )
                        }

                        is Told.OfGuests -> {
                            val notice = it.notice
                            val seen = { dealings.send { household.markSeen(notice.id) } }
                            GuestNoticeCard(
                                notice,
                                labels,
                                onOpen = {
                                    if (!notice.isSeen) seen()
                                    nav.open(GuestsRoute)
                                },
                                onSeen = seen,
                                Modifier.animateItem(),
                            )
                        }

                        is Told.OfTrash -> {
                            val notice = it.notice
                            NoticeCard(
                                notice,
                                covers,
                                labels,
                                onRestore = {
                                    val count = notice.inTrash.size
                                    scope.launch {
                                        val keys = notice.inTrash.toLongArray()
                                        if (!library.change(Change.RESTORE, keys)) return@launch
                                        messages.showSnackbar(labels.count(R.plurals.notice_restored, count))
                                    }
                                },
                                onShow = { nav.open(NoticeTrashRoute(notice.id)) },
                                onSeen = { dealings.send { household.markSeen(notice.id) } },
                                Modifier.animateItem(),
                            )
                        }
                    }
                }
                if (isMember) {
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
        }
        Messages(library, messages, Modifier.align(Alignment.BottomCenter).safeDrawingPadding())
    }
}

/** A notice of any kind. */
internal sealed interface Told {
    val id: String

    class OfTrash(
        val notice: Notice,
    ) : Told {
        override val id: String get() = notice.id
    }

    class OfAlbum(
        val notice: AlbumNotice,
    ) : Told {
        override val id: String get() = notice.id
    }

    class OfGuests(
        val notice: GuestNotice,
    ) : Told {
        override val id: String get() = notice.id
    }
}

/** The [notices] of all kinds, the newest first; only a member of the shared library is told of the trash. */
internal fun told(
    notices: Notices,
    isMember: Boolean,
): List<Told> {
    val trash = notices.entries.filter { isMember }.map { it.updatedAt to Told.OfTrash(it) }
    val albums = notices.albums.map { it.createdAt to Told.OfAlbum(it) }
    val guests = notices.guests.map { it.updatedAt to Told.OfGuests(it) }
    return (trash + albums + guests).sortedByDescending { it.first }.map { it.second }
}

@Composable
private fun AlbumNoticeCard(
    notice: AlbumNotice,
    labels: Labels,
    onOpen: () -> Unit,
    onSeen: () -> Unit,
    modifier: Modifier = Modifier,
) = NoticeFrame(modifier) {
    val may = if (notice.canAdd) R.string.notices_album_contributor else R.string.notices_album_viewer
    NoticeText(
        notice.isSeen,
        stringResource(R.string.notices_album, notice.owner, notice.name),
        listOf(labels.momentHere(notice.createdAt), stringResource(may)),
    )
    NoticeActions(notice.isSeen, onSeen) {
        FilledTonalButton(onOpen) { Text(stringResource(R.string.notices_album_open)) }
    }
}

@Composable
private fun GuestNoticeCard(
    notice: GuestNotice,
    labels: Labels,
    onOpen: () -> Unit,
    onSeen: () -> Unit,
    modifier: Modifier = Modifier,
) = NoticeFrame(modifier) {
    val ends = notice.expiresAt
    val guest = stringResource(R.string.guests_named, notice.guest.withinSentence())
    NoticeText(
        notice.isSeen,
        when {
            ends != null -> labels.count(R.plurals.notices_guests_expire, notice.count, labels.dayHere(ends))
            notice.others -> labels.count(R.plurals.notices_guests_others, notice.count, guest)
            else -> labels.count(R.plurals.notices_guests, notice.count, guest)
        },
        listOf(
            labels.momentHere(notice.updatedAt),
            notice.album?.let { stringResource(R.string.guests_for_album, it) }
                ?: stringResource(R.string.guests_album_gone),
        ),
    )
    NoticeActions(notice.isSeen, onSeen) {
        FilledTonalButton(onOpen) { Text(stringResource(R.string.notices_guests_open)) }
    }
}

/** The one [button] of a notice, and what puts it aside. */
@Composable
private fun NoticeActions(
    isSeen: Boolean,
    onSeen: () -> Unit,
    button: @Composable () -> Unit,
) = Row(verticalAlignment = Alignment.CenterVertically) {
    Box(Modifier.weight(1f)) { button() }
    if (!isSeen) IconAction(R.drawable.lucide_check, stringResource(R.string.notice_mark_seen), onClick = onSeen)
}

@Composable
private fun NoticeFrame(
    modifier: Modifier,
    content: @Composable ColumnScope.() -> Unit,
) {
    Readable(modifier) {
        Surface(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp),
            shape = MaterialTheme.shapes.extraLarge,
            color = MaterialTheme.colorScheme.surfaceContainer,
        ) { Column(Modifier.padding(20.dp), Arrangement.spacedBy(12.dp), content = content) }
    }
}

/** Read out as one. */
@Composable
private fun NoticeText(
    isSeen: Boolean,
    title: String,
    details: List<String>,
) {
    Column(Modifier.semantics(mergeDescendants = true) { heading() }, Arrangement.spacedBy(4.dp)) {
        if (!isSeen) Badge { Text(stringResource(R.string.notice_new)) }
        Text(title, style = MaterialTheme.typography.titleMedium)
        Text(
            details.joinToString(" · "),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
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
) = NoticeFrame(modifier) {
    NoticeText(
        notice.isSeen,
        noticeText(notice, labels),
        listOfNotNull(
            labels.momentHere(notice.updatedAt),
            outcome(R.string.notice_in_trash, notice.inTrash.size, labels),
            outcome(R.string.notice_deleted, notice.deleted, labels),
        ),
    )
    if (notice.previews.isNotEmpty()) {
        val show = stringResource(R.string.notice_show)
        Row(
            Modifier
                .clip(MaterialTheme.shapes.medium)
                .clickable(role = Role.Button, onClick = onShow)
                .semantics { contentDescription = show },
            Arrangement.spacedBy(6.dp),
        ) {
            notice.previews.forEach {
                val tile = Modifier.weight(1f, fill = false).size(PreviewSize)
                CoverImage(it, covers, tile.clip(MaterialTheme.shapes.medium))
            }
        }
    }
    if (notice.inTrash.isNotEmpty() || !notice.isSeen) {
        NoticeActions(notice.isSeen, onSeen) {
            if (notice.inTrash.isNotEmpty()) {
                FilledTonalButton(onRestore) { Text(stringResource(R.string.action_restore)) }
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
                TellingLine(stringResource(R.string.notice_show_all)) { nav.open(TrashRoute) }
            }
        },
        instead = nothing,
    )
}
