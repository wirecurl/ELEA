package elea.android.ui.albums

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.AssistChip
import androidx.compose.material3.AssistChipDefaults
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.repeatOnLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.AlbumLinksRoute
import elea.android.ui.CriteriaRoute
import elea.android.ui.Nav
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Page
import elea.android.ui.components.pageScroll
import elea.android.ui.household.Asked
import elea.android.ui.photos.Absence
import elea.android.ui.photos.Action
import elea.android.ui.photos.Notice
import elea.android.ui.photos.PhotoSource
import elea.android.ui.photos.Photos
import elea.android.ui.photos.PhotosPage
import elea.android.ui.photos.PhotosState
import elea.android.ui.photos.Statement
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.rememberPhotos
import elea.android.ui.photos.rememberPhotosState
import elea.core.ApiException
import elea.store.Album
import elea.store.AlbumChange
import elea.store.AlbumOrder
import elea.store.AlbumRole
import elea.store.Library
import elea.store.TimelineView
import kotlinx.coroutines.launch
import java.time.ZonedDateTime

/** The photos and videos of the album with this [id]. */
@Composable
fun AlbumPage(
    albums: Albums,
    id: String,
    nav: Nav,
) {
    val all by albums.all.collectAsStateWithLifecycle()
    val found = all?.firstOrNull { it.id == id }
    var asked by rememberSaveable { mutableStateOf<AlbumQuestion?>(null) }
    // An album the user deletes or leaves here stays while its page moves out.
    var last by remember { mutableStateOf(found) }
    var closes by remember { mutableStateOf(false) }
    if (found != null) last = found
    val album = found ?: last.takeIf { closes || asked == AlbumQuestion.LEAVE }
    if (album == null) {
        if (all != null) MissingAlbum(nav::back)
        return
    }

    val library = albums.library
    val scope = rememberCoroutineScope()
    val close = {
        if (!closes) {
            closes = true
            nav.back()
        }
    }
    var asks by remember { mutableStateOf(false) }
    val problem by rememberReading(library, id, album.order)
    val status by library.status.collectAsStateWithLifecycle()
    val photos = rememberPhotos(library, TimelineView.Album(id, album.order))
    val chosenCover by rememberUpdatedState(album.cover?.key.takeIf { album.isCoverChosen })
    val shown =
        remember(photos, album.isSmart, album.role) {
            AlbumPhotos(photos, album.isSmart, album.role, chosenCover = { chosenCover })
        }
    val state = rememberPhotosState()
    val refresh: () -> Unit = { scope.launch { library.refresh() } }
    PhotosPage(
        shown,
        album.name,
        state,
        nav::back,
        actions = {
            if (album.count > 1) {
                AlbumOrderMenu(album.order) {
                    // The photo at the top would else take the page along to where it goes.
                    state.grid.jumpTo(0f)
                    scope.launch { library.setOrder(id, it) }
                }
            }
            Box {
                IconButton({ asks = true }) {
                    EleaIcon(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.album_actions))
                }
                AlbumMenu(album, asks, onDismiss = { asks = false }, nav) { asked = it }
            }
        },
        header = {
            AboutAlbum(album, onEdit = { nav.open(CriteriaRoute(id)) }) {
                if (album.role == AlbumRole.OWNER) LinksOfAlbum(library, id) { nav.open(AlbumLinksRoute(id)) }
            }
        },
        instead =
            if (album.isRead || photos.timeline?.size != 0) {
                null
            } else {
                { covered -> Unread(hasFailed = problem != null || status.problem != null, state, covered, refresh) }
            },
        // What keeps all of the library from being up to date is told anyway.
        notice = Notice(R.string.album_read_failed, refresh).takeIf { problem != null && status.problem == null },
    )
    LaunchedEffect(found == null) { if (found == null) close() }
    asked?.let { question ->
        AlbumDialog(
            question,
            album,
            library,
            onChange = {
                asked = null
                scope.launch { library.change(listOf(it)) }
                if (it is AlbumChange.Delete) close()
            },
            onLeft = {
                asked = null
                close()
            },
            onDismiss = { asked = null },
        )
    }
}

/**
 * The photos of an album, which can only be taken out of one that somebody fills by hand. [chosenCover] tells which one
 * its owner chose.
 */
private class AlbumPhotos(
    photos: Photos,
    isSmart: Boolean,
    private val role: AlbumRole,
    private val chosenCover: () -> Long?,
) : PhotoSource by photos {
    override val takesOut = !isSmart

    override fun ofCover(key: Long) =
        when {
            role != AlbumRole.OWNER -> null
            key == chosenCover() -> Action.RESET_COVER
            else -> Action.USE_AS_COVER
        }

    override val absence =
        when {
            isSmart -> {
                val text = if (role == AlbumRole.OWNER) R.string.smart_empty_text else R.string.smart_empty_shared
                Absence(R.drawable.lucide_sparkles, R.string.smart_empty_title, text)
            }

            role == AlbumRole.VIEWER -> {
                Absence(R.drawable.lucide_images, R.string.album_empty_title, R.string.album_empty_shared)
            }

            else -> {
                photos.absence
            }
        }
}

/** Keeps the album with this [id] up to date in its [order] while its page is seen, and tells what prevents that. */
@Composable
private fun rememberReading(
    library: Library,
    id: String,
    order: AlbumOrder,
): State<ApiException?> {
    val problem = remember(library, id) { mutableStateOf<ApiException?>(null) }
    val lifecycle = LocalLifecycleOwner.current
    LaunchedEffect(library, id, order, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            library.reading(id, order).collect { problem.value = it }
        }
    }
    return problem
}

/**
 * Whose the [album] is, who else sees it, and that it fills itself; [onEdit] is for criteria that need it. The [links]
 * follow.
 */
@Composable
private fun AboutAlbum(
    album: Album,
    onEdit: () -> Unit,
    links: @Composable () -> Unit,
) {
    val about = rememberLabels().about(album)
    val saysSomething = about.isNotEmpty() || album.lacksCriteria
    Column(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
            .padding(start = 20.dp, end = 20.dp, bottom = if (saysSomething) 12.dp else 0.dp),
        Arrangement.spacedBy(8.dp),
    ) {
        if (about.isNotEmpty()) {
            Text(
                about.joinToString(" · "),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
        if (album.lacksCriteria) {
            CriteriaGone()
            Text(stringResource(R.string.smart_criteria_gone_text), style = MaterialTheme.typography.bodyMedium)
            OutlinedButton(onEdit) { Text(stringResource(R.string.smart_edit)) }
        }
        links()
    }
}

/** How many links show the album with this [id] and how many of them have expired, as far as the server can be asked. */
@Composable
private fun LinksOfAlbum(
    library: Library,
    id: String,
    onOpen: () -> Unit,
) {
    val told = viewModel(key = "links") { Asked { library.albumLinks(id) } }
    // Also after some were made or revoked on the page above.
    LaunchedEffect(told) { told.load() }
    val links = told.value.orEmpty()
    if (links.isEmpty()) return
    val labels = rememberLabels()
    val expired = remember(links) { links.count { it.stateAt(ZonedDateTime.now()) == LinkState.EXPIRED } }
    val texts =
        listOfNotNull(
            labels.count(R.plurals.album_links, links.size),
            if (expired > 0) stringResource(R.string.album_links_expired, labels.number(expired)) else null,
        )
    AssistChip(
        onOpen,
        label = { Text(texts.joinToString(" · ")) },
        leadingIcon = {
            EleaIcon(
                if (expired > 0) R.drawable.lucide_clock_alert else R.drawable.lucide_link,
                null,
                size = AssistChipDefaults.IconSize,
            )
        },
    )
}

/** Stands for the photos of an album that has yet to be read for the first time. */
@Composable
private fun Unread(
    hasFailed: Boolean,
    state: PhotosState,
    covered: PaddingValues,
    onRetry: () -> Unit,
) {
    if (!hasFailed) {
        return Statement(null, R.string.album_loading, R.string.album_loading_text, state.empty, covered)
    }
    Statement(
        R.drawable.lucide_cloud_off,
        R.string.album_not_loaded_title,
        R.string.album_not_loaded_text,
        state.empty,
        covered,
    ) {
        OutlinedButton(onRetry) { Text(stringResource(R.string.try_again)) }
    }
}

/** For an album that was deleted elsewhere while it was open here. */
@Composable
private fun MissingAlbum(onBack: () -> Unit) {
    val scroll = rememberScrollState()
    Page(stringResource(R.string.albums), scroll.pageScroll(), onBack = onBack) { covered ->
        Statement(
            R.drawable.lucide_square_library,
            R.string.album_not_found_title,
            R.string.album_not_found_text,
            scroll,
            covered,
        )
    }
}
