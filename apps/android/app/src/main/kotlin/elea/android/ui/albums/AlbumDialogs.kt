package elea.android.ui.albums

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.AlertDialog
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
import elea.android.R
import elea.android.ui.components.announced

/** Asks for the name of an album; [onConfirm] gets one that the server takes. */
@Composable
internal fun NameDialog(
    title: String,
    confirm: String,
    onConfirm: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val typed = rememberTextFieldState()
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
