package elea.android.ui.albums

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.NameDialog
import elea.store.Album
import elea.store.AlbumChange

/** What a user is asked before it happens to an album. */
internal enum class AlbumQuestion { RENAME, DELETE }

/** What can be done with an album as a whole. */
@Composable
internal fun AlbumMenu(
    open: Boolean,
    onDismiss: () -> Unit,
    onShare: () -> Unit,
    onAsk: (AlbumQuestion) -> Unit,
) {
    DropdownMenu(open, onDismiss) {
        val choose = { action: () -> Unit ->
            onDismiss()
            action()
        }
        MenuItem(R.drawable.lucide_pencil, R.string.album_rename) { choose { onAsk(AlbumQuestion.RENAME) } }
        MenuItem(R.drawable.lucide_link, R.string.album_share) { choose(onShare) }
        MenuItem(R.drawable.lucide_trash, R.string.album_delete) { choose { onAsk(AlbumQuestion.DELETE) } }
    }
}

@Composable
private fun MenuItem(
    @DrawableRes icon: Int,
    @StringRes label: Int,
    onClick: () -> Unit,
) {
    DropdownMenuItem(
        text = { Text(stringResource(label)) },
        leadingIcon = { EleaIcon(icon, null, size = 20.dp) },
        onClick = onClick,
    )
}

/** Asks the [question] about the [album]; [onChange] gets the answer. */
@Composable
internal fun AlbumDialog(
    question: AlbumQuestion,
    album: Album,
    onChange: (AlbumChange) -> Unit,
    onDismiss: () -> Unit,
) {
    when (question) {
        AlbumQuestion.RENAME -> {
            NameDialog(
                stringResource(R.string.album_rename_title),
                stringResource(R.string.album_rename),
                onConfirm = { onChange(AlbumChange.Rename(album.id, it)) },
                onDismiss,
                initial = album.name,
            )
        }

        AlbumQuestion.DELETE -> {
            AlertDialog(
                onDismissRequest = onDismiss,
                title = { Text(stringResource(R.string.album_delete_title, album.name)) },
                text = { Text(stringResource(R.string.album_delete_text)) },
                confirmButton = {
                    TextButton({ onChange(AlbumChange.Delete(album.id)) }) {
                        Text(stringResource(R.string.album_delete))
                    }
                },
                dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
            )
        }
    }
}
