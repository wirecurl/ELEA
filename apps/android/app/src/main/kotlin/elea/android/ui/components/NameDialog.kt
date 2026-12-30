package elea.android.ui.components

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

/**
 * Asks for a name; [onConfirm] gets one that the server takes, in which [problemOf] finds nothing wrong. While that is
 * [busy] with it, nothing can be done, and the [failure] says why it did not take it after all.
 */
@Composable
internal fun NameDialog(
    title: String,
    confirm: String,
    onConfirm: (String) -> Unit,
    onDismiss: () -> Unit,
    initial: String = "",
    busy: Boolean = false,
    failure: String? = null,
    problemOf: (String) -> Int? = ::nameProblem,
    /** What a name leads to, where that is worth a word. */
    describe: (String) -> String? = { null },
) {
    val typed = rememberTextFieldState(initial)
    val focus = remember { FocusRequester() }
    // Nothing is wrong yet before the user is done.
    var tried by remember { mutableStateOf(false) }
    val name = nameOf(typed.text)
    val problem = problemOf(name).takeIf { tried }?.let { stringResource(it) } ?: failure
    val support = problem ?: describe(name)
    val submit = {
        tried = true
        if (problemOf(name) == null && !busy) onConfirm(name)
    }
    LaunchedEffect(focus) { focus.requestFocus() }
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        title = { Text(title) },
        text = {
            OutlinedTextField(
                typed,
                Modifier.fillMaxWidth().focusRequester(focus),
                label = { Text(stringResource(R.string.name)) },
                readOnly = busy,
                supportingText = support?.let { { Text(it, Modifier.announced()) } },
                isError = problem != null,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
                onKeyboardAction = { submit() },
                lineLimits = TextFieldLineLimits.SingleLine,
                shape = MaterialTheme.shapes.large,
            )
        },
        confirmButton = { TextButton(submit, enabled = !busy) { Text(confirm) } },
        dismissButton = { TextButton(onDismiss, enabled = !busy) { Text(stringResource(R.string.cancel)) } },
    )
}

/** The most characters the server takes for a name or a label. */
private const val MAX_NAME = 100

/** What the server makes of a name: nothing around it, and no control characters, which it refuses. */
internal fun nameOf(typed: CharSequence): String =
    typed.map { if (it.isISOControl()) ' ' else it }.joinToString("").trim()

/** Whether the server takes this many characters, which it counts as Unicode does. */
internal fun fits(
    name: String,
    most: Int = MAX_NAME,
): Boolean = name.codePointCount(0, name.length) <= most

@StringRes
internal fun nameProblem(name: String): Int? = nameProblem(name, MAX_NAME, R.string.name_too_long)

/** The same for what may have at most so many characters, or is [tooLong]. */
@StringRes
internal fun nameProblem(
    name: String,
    most: Int,
    @StringRes tooLong: Int,
): Int? =
    when {
        name.isEmpty() -> R.string.name_missing
        !fits(name, most) -> tooLong
        else -> null
    }
