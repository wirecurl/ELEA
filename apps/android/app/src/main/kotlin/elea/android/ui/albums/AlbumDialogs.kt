package elea.android.ui.albums

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.announced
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

/** Asks for the name of an album; [onConfirm] gets one that the server takes. */
@Composable
internal fun NameDialog(
    title: String,
    confirm: String,
    onConfirm: (String) -> Unit,
    onDismiss: () -> Unit,
    initial: String = "",
) {
    val typed = rememberTextFieldState(initial)
    val focus = remember { FocusRequester() }
    // Nothing is wrong yet before the user is done.
    var tried by remember { mutableStateOf(false) }
    val name = nameOf(typed.text)
    val problem = nameProblem(name).takeIf { tried }
    val submit = {
        tried = true
        if (nameProblem(name) == null) onConfirm(name)
    }
    LaunchedEffect(focus) { focus.requestFocus() }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            OutlinedTextField(
                typed,
                Modifier.fillMaxWidth().focusRequester(focus),
                label = { Text(stringResource(R.string.name)) },
                supportingText =
                    problem?.let { { Text(stringResource(it), Modifier.announced()) } },
                isError = problem != null,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                onKeyboardAction = { submit() },
                lineLimits = TextFieldLineLimits.SingleLine,
                shape = MaterialTheme.shapes.large,
            )
        },
        confirmButton = { TextButton(submit) { Text(confirm) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** The most characters the server takes for a name or a label. */
private const val MAX_NAME = 100

/** What the server makes of a name: nothing around it, and no control characters, which it refuses. */
internal fun nameOf(typed: CharSequence): String =
    typed.map { if (it.isISOControl()) ' ' else it }.joinToString("").trim()

/** Whether the server takes this many characters, which it counts as Unicode does. */
internal fun fits(name: String): Boolean = name.codePointCount(0, name.length) <= MAX_NAME

@StringRes
internal fun nameProblem(name: String): Int? =
    when {
        name.isEmpty() -> R.string.name_missing
        !fits(name) -> R.string.name_too_long
        else -> null
    }
