package elea.android.ui.albums

import android.content.ClipData
import android.content.ClipDescription
import android.content.Context
import android.content.Intent
import android.os.PersistableBundle
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.Form
import elea.android.ui.components.IconAction
import elea.android.ui.components.MainButton
import elea.store.NewAlbumLink
import kotlinx.coroutines.launch
import java.time.ZoneId

/** Makes a link to the album with this id, and shows its address, which nobody can look up later. */
@Composable
fun NewAlbumLinkPage(
    albums: Albums,
    album: String,
    nav: Nav,
) {
    val library = albums.library
    val form = viewModel { LinkFormModel<NewAlbumLink, String> { library.createAlbumLink(album, it) } }
    val all by albums.all.collectAsStateWithLifecycle()
    val isSmart = all?.firstOrNull { it.id == album }?.isSmart == true
    val address = form.answer
    if (address != null) return CreatedLink(address, nav)
    LinkForm(form, null, isSmart, rememberGuestsMayAdd(library), canChooseLinkFiles(library), nav) {
        // The form asked about that before.
        form.send(it.link(ZoneId.systemDefault(), acceptsFuturePhotos = isSmart))
    }
}

/** Shows the [address] of the new link, the only time anyone can see it. */
@Composable
private fun CreatedLink(
    address: String,
    nav: Nav,
) {
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    var copied by remember { mutableStateOf(false) }
    Form(stringResource(R.string.link_created_title), nav::back) {
        Text(
            stringResource(R.string.link_created_once),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyLarge,
        )
        Surface(
            Modifier.fillMaxWidth(),
            shape = MaterialTheme.shapes.large,
            color = MaterialTheme.colorScheme.surfaceContainerHighest,
        ) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                SelectionContainer(Modifier.weight(1f)) {
                    Text(address, Modifier.padding(16.dp), style = MaterialTheme.typography.bodyLarge)
                }
                IconAction(
                    if (copied) R.drawable.lucide_check else R.drawable.lucide_copy,
                    stringResource(if (copied) R.string.link_copied else R.string.link_copy),
                    Modifier.padding(end = 4.dp),
                ) {
                    scope.launch {
                        clipboard.setClipEntry(ClipEntry(secret(address)))
                        copied = true
                    }
                }
            }
        }
        MainButton(stringResource(R.string.link_send)) { context.share(address) }
        TextButton(nav::back, Modifier.fillMaxWidth().heightIn(min = 52.dp)) { Text(stringResource(R.string.done)) }
    }
}

private fun Context.share(address: String) {
    val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, address)
    startActivity(Intent.createChooser(send, null))
}

/** For the clipboard, which must not show it to whoever looks at the screen. */
private fun secret(address: String): ClipData =
    ClipData.newPlainText(null, address).apply {
        // The name of ClipDescription.EXTRA_IS_SENSITIVE, which Android 12 and older know too, but not the constant.
        description.extras = PersistableBundle().apply { putBoolean("android.content.extra.IS_SENSITIVE", true) }
    }
