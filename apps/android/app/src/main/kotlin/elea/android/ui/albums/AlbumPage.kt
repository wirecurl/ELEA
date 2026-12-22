package elea.android.ui.albums

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.IconButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.AlbumLinksRoute
import elea.android.ui.Nav
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Page
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.CollectionPage
import elea.android.ui.photos.Statement
import elea.store.AlbumChange
import elea.store.TimelineView
import kotlinx.coroutines.launch

/** The photos and videos of the album with this [id]. */
@Composable
fun AlbumPage(
    albums: Albums,
    id: String,
    nav: Nav,
) {
    val all by albums.all.collectAsStateWithLifecycle()
    val found = all?.firstOrNull { it.id == id }
    // An album the user deletes here stays while its page moves out.
    var last by remember { mutableStateOf(found) }
    var deleted by remember { mutableStateOf(false) }
    if (found != null) last = found
    val album = found ?: last.takeIf { deleted }
    if (album == null) {
        if (all != null) MissingAlbum(nav::back)
        return
    }

    val library = albums.library
    val scope = rememberCoroutineScope()
    var asked by rememberSaveable { mutableStateOf<AlbumQuestion?>(null) }
    var asks by remember { mutableStateOf(false) }
    CollectionPage(library, TimelineView.Album(id), album.name, nav::back) {
        Box {
            IconButton({ asks = true }) {
                EleaIcon(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.album_actions))
            }
            AlbumMenu(asks, onDismiss = { asks = false }, onShare = { nav.open(AlbumLinksRoute(id)) }) { asked = it }
        }
    }
    asked?.let { question ->
        AlbumDialog(
            question,
            album,
            onChange = {
                asked = null
                scope.launch { library.change(listOf(it)) }
                if (it is AlbumChange.Delete) {
                    deleted = true
                    nav.back()
                }
            },
            onDismiss = { asked = null },
        )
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
