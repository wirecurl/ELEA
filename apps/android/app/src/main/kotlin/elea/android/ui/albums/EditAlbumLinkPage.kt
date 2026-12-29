package elea.android.ui.albums

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.Form
import elea.android.ui.household.Asked
import elea.store.AlbumLinkChange
import java.time.ZoneId

/** Changes a [link] of an [album], whose address and password nobody can look up. */
@Composable
fun EditAlbumLinkPage(
    albums: Albums,
    album: String,
    link: String,
    nav: Nav,
) {
    val library = albums.library
    val told = viewModel { Asked { library.albumLinks(album) } }
    LaunchedEffect(told) { if (told.value == null) told.load() }
    val links = told.value
    val saved = links?.firstOrNull { it.id == link }
    if (saved == null) {
        return Form(stringResource(R.string.link_edit_title), nav::back) {
            if (links == null) {
                LinksToCome(told.failure, told::load)
            } else {
                Text(stringResource(R.string.link_gone), style = MaterialTheme.typography.bodyLarge)
            }
        }
    }
    val form = viewModel { LinkFormModel<AlbumLinkChange, Unit> { library.changeAlbumLink(album, link, it) } }
    val isSaved = form.answer != null
    LaunchedEffect(isSaved) { if (isSaved) nav.back() }
    val all by albums.all.collectAsStateWithLifecycle()
    val isSmart = all?.firstOrNull { it.id == album }?.isSmart == true
    LinkForm(form, saved, isSmart, rememberGuestsMayAdd(library), canChooseLinkFiles(library), nav) {
        val change = it.changeOf(saved, ZoneId.systemDefault())
        if (change.isEmpty) nav.back() else form.send(change)
    }
}
