package elea.android.ui.albums

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.NameDialog
import elea.android.ui.photos.rememberLabels
import elea.store.Album
import elea.store.AlbumChange
import elea.store.Library

/** More albums than fit on a screen are searched. */
private const val SEARCHED_FROM = 9

/**
 * Asks which albums the photos with these [keys] go to, one or several, and makes a new one on the way. [onAdd] gets
 * what that changes, and what to tell the user once it is done.
 */
@Composable
internal fun AddToAlbum(
    library: Library,
    keys: LongArray,
    onAdd: (List<AlbumChange>, String) -> Unit,
    onDismiss: () -> Unit,
) {
    // They may be gone meanwhile, or were too many to be kept while the app was closed.
    if (keys.isEmpty()) return LaunchedEffect(Unit) { onDismiss() }
    val read by remember(library) { library.albums() }.collectAsStateWithLifecycle(null)
    val albums = read?.filter(Album::takesPhotos) ?: return
    val resources = LocalResources.current
    AlbumPicker(
        albums,
        initial = emptyList(),
        confirm = stringResource(R.string.album_add),
        confirmNew = stringResource(R.string.album_create_and_add),
        mayBeNone = false,
        onChoose = { made, ids ->
            val all =
                listOfNotNull(made?.let { it.album to it.name }) +
                    albums.filter { it.id in ids }.map { it.id to it.name }
            val message =
                if (all.size == 1) {
                    resources.getString(R.string.album_added, all.single().second)
                } else {
                    resources.getQuantityString(R.plurals.album_added_several, all.size, all.size)
                }
            onAdd(listOfNotNull(made) + all.map { (id, _) -> AlbumChange.Add(id, keys) }, message)
        },
        onDismiss,
    )
}

/**
 * Asks for one or several of the [albums], of which the [initial] ones are chosen at first, or for the name of a new
 * one. [onChoose] gets the new one, if any, and the ids of the others.
 */
@Composable
internal fun AlbumPicker(
    albums: List<Album>,
    initial: List<String>,
    confirm: String,
    confirmNew: String,
    mayBeNone: Boolean,
    onChoose: (made: AlbumChange.Create?, ids: List<String>) -> Unit,
    onDismiss: () -> Unit,
) {
    var chosen by rememberSaveable { mutableStateOf(initial) }
    var naming by rememberSaveable { mutableStateOf(false) }
    if (albums.isNotEmpty()) {
        AlbumSheet(
            albums,
            chosen,
            confirm,
            canConfirm = mayBeNone || chosen.isNotEmpty(),
            onToggle = { chosen = if (it in chosen) chosen - it else chosen + it },
            onNew = { naming = true },
            onConfirm = { onChoose(null, chosen) },
            onDismiss,
        )
    }
    if (naming || albums.isEmpty()) {
        NameDialog(
            stringResource(R.string.album_new),
            confirmNew,
            onConfirm = { onChoose(AlbumChange.Create(it), chosen) },
            onDismiss = { if (albums.isEmpty()) onDismiss() else naming = false },
        )
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun AlbumSheet(
    albums: List<Album>,
    chosen: List<String>,
    confirm: String,
    canConfirm: Boolean,
    onToggle: (String) -> Unit,
    onNew: () -> Unit,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val sought = rememberTextFieldState()
    val matching = albumsMatching(albums, sought.text)
    ModalBottomSheet(onDismiss, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
        BoxWithConstraints {
            // A phone held sideways has no room for the button beside the keyboard: it scrolls with the rest.
            val cramped = maxHeight < 320.dp
            val button: @Composable () -> Unit = {
                Button(
                    onConfirm,
                    Modifier.fillMaxWidth().padding(top = 12.dp).heightIn(min = 52.dp),
                    enabled = canConfirm,
                ) { Text(confirm) }
            }
            Column(Modifier.padding(start = 20.dp, end = 20.dp, bottom = 16.dp)) {
                LazyColumn(Modifier.weight(1f, fill = false)) {
                    item {
                        Text(
                            stringResource(R.string.album_add_title),
                            Modifier.padding(bottom = 12.dp).semantics { heading() },
                            style = MaterialTheme.typography.titleLarge,
                        )
                    }
                    if (albums.size >= SEARCHED_FROM) item { SearchField(sought) }
                    item { NewRow(onNew) }
                    items(matching, key = { it.id }) { AlbumRow(it, it.id in chosen) { onToggle(it.id) } }
                    if (matching.isEmpty()) {
                        item {
                            Text(
                                stringResource(R.string.album_search_empty),
                                Modifier.padding(vertical = 12.dp),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.bodyLarge,
                            )
                        }
                    }
                    if (cramped) item { button() }
                }
                if (!cramped) button()
            }
        }
    }
}

@Composable
private fun SearchField(sought: TextFieldState) {
    OutlinedTextField(
        sought,
        Modifier.fillMaxWidth().padding(bottom = 12.dp),
        placeholder = { Text(stringResource(R.string.album_search)) },
        leadingIcon = { EleaIcon(R.drawable.lucide_search, null, size = 20.dp) },
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
        lineLimits = TextFieldLineLimits.SingleLine,
        shape = MaterialTheme.shapes.large,
    )
}

/** The albums whose name contains what is [sought], whatever its case. */
internal fun albumsMatching(
    albums: List<Album>,
    sought: CharSequence,
): List<Album> = albums.filter { it.name.contains(sought.trim(), ignoreCase = true) }

@Composable
private fun NewRow(onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().clickable(role = Role.Button, onClick = onClick).heightIn(min = 56.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
    ) {
        EleaIcon(R.drawable.lucide_plus, null, size = 24.dp, tint = MaterialTheme.colorScheme.primary)
        Text(
            stringResource(R.string.album_new),
            color = MaterialTheme.colorScheme.primary,
            style = MaterialTheme.typography.titleMedium,
        )
    }
}

@Composable
private fun AlbumRow(
    album: Album,
    chosen: Boolean,
    onToggle: () -> Unit,
) {
    val labels = rememberLabels()
    Row(
        Modifier
            .fillMaxWidth()
            .toggleable(chosen, role = Role.Checkbox) { onToggle() }
            .heightIn(min = 56.dp)
            .padding(vertical = 6.dp),
        Arrangement.spacedBy(16.dp),
        Alignment.CenterVertically,
    ) {
        Checkbox(chosen, onCheckedChange = null, Modifier.size(24.dp))
        Column(Modifier.weight(1f)) {
            Text(
                album.name,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                (listOf(labels.count(R.plurals.timeline_count, album.count)) + labels.about(album)).joinToString(" · "),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}
