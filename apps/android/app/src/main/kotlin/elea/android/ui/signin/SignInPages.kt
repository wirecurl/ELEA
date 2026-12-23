package elea.android.ui.signin

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.addressText
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Form
import elea.android.ui.components.MainButton
import elea.android.ui.components.Progress
import elea.android.ui.components.announced
import elea.android.ui.problemText
import elea.core.Problem
import elea.core.SessionState
import kotlinx.coroutines.flow.drop
import okhttp3.HttpUrl

@Composable
internal fun ServerPage(
    model: SignInViewModel,
    problem: Problem?,
    onContinue: (String) -> Unit,
    onBack: (() -> Unit)?,
) {
    val address =
        rememberTextFieldState(
            model.server
                ?.toString()
                ?.removeSuffix("/")
                .orEmpty(),
        )
    ClearsProblems(model, address)
    Form(stringResource(R.string.server_title, stringResource(R.string.app_name)), onBack) {
        Text(
            stringResource(R.string.server_text),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyLarge,
        )
        val invalid = model.addressProblem?.let { addressText(it) }
        OutlinedTextField(
            address,
            Modifier.fillMaxWidth(),
            // Disabled, it would lose the focus and close the keyboard for the moment the check takes.
            readOnly = model.busy,
            label = { Text(stringResource(R.string.server_address)) },
            placeholder = { Text("https://photos.example.com") },
            supportingText = invalid?.let { { Text(it, Modifier.announced()) } },
            isError = invalid != null,
            keyboardOptions =
                KeyboardOptions(
                    KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                    KeyboardType.Uri,
                    ImeAction.Go,
                ),
            onKeyboardAction = { onContinue(address.text.toString()) },
            lineLimits = TextFieldLineLimits.SingleLine,
            shape = MaterialTheme.shapes.large,
        )
        ProblemText(problem)
        MainButton(stringResource(R.string.next), busy = model.busy) { onContinue(address.text.toString()) }
    }
}

@Composable
internal fun CredentialsPage(
    server: HttpUrl,
    model: SignInViewModel,
    problem: Problem?,
    expired: SessionState.Expired?,
    startsBrowser: Boolean,
    onSignIn: (username: String) -> Unit,
    onBrowser: () -> Unit,
    onChangeServer: () -> Unit,
    countUnsent: suspend (SessionState.Expired) -> Int,
    onForget: () -> Unit,
    onBack: (() -> Unit)?,
) {
    val username = rememberTextFieldState(expired?.me?.username.orEmpty())
    ClearsProblems(model, username, model.password)
    val idle = !model.busy && !startsBrowser
    val complete = username.text.isNotBlank() && model.password.text.isNotEmpty()
    val submit = { if (idle && complete) onSignIn(username.text.toString()) }
    Form(stringResource(if (expired == null) R.string.sign_in else R.string.sign_in_again), onBack) {
        if (expired != null) {
            Text(
                stringResource(R.string.sign_in_again_text, server.host),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        TextButton(onChangeServer, enabled = idle, contentPadding = PaddingValues()) {
            EleaIcon(R.drawable.lucide_server, null, size = 18.dp)
            Text(
                server.toString().removeSuffix("/"),
                Modifier.weight(1f, fill = false).padding(start = 8.dp, end = 12.dp),
                color = MaterialTheme.colorScheme.onSurface,
            )
            Text(stringResource(R.string.change))
        }
        OutlinedTextField(
            username,
            Modifier.fillMaxWidth().semantics { contentType = ContentType.Username },
            readOnly = !idle,
            label = { Text(stringResource(R.string.username)) },
            keyboardOptions =
                KeyboardOptions(
                    KeyboardCapitalization.None,
                    autoCorrectEnabled = false,
                    imeAction = ImeAction.Next,
                ),
            lineLimits = TextFieldLineLimits.SingleLine,
            shape = MaterialTheme.shapes.large,
        )
        OutlinedSecureTextField(
            model.password,
            Modifier.fillMaxWidth().semantics { contentType = ContentType.Password },
            label = { Text(stringResource(R.string.password)) },
            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Go),
            onKeyboardAction = { submit() },
            shape = MaterialTheme.shapes.large,
        )
        ProblemText(problem)
        MainButton(stringResource(R.string.sign_in), enabled = complete && !startsBrowser, model.busy) { submit() }
        OutlinedButton(onBrowser, Modifier.fillMaxWidth().heightIn(min = 52.dp), enabled = idle) {
            if (startsBrowser) Progress() else Text(stringResource(R.string.sign_in_browser))
        }
        Text(
            stringResource(R.string.sign_in_browser_text),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
        if (expired != null) ForgetButton(expired, idle, countUnsent, onForget)
    }
}

/** Without signing in again, the account can only be removed. */
@Composable
private fun ForgetButton(
    expired: SessionState.Expired,
    enabled: Boolean,
    countUnsent: suspend (SessionState.Expired) -> Int,
    onForget: () -> Unit,
) {
    var asking by rememberSaveable { mutableStateOf(false) }
    TextButton({ asking = true }, Modifier.fillMaxWidth(), enabled) { Text(stringResource(R.string.forget)) }
    if (asking) {
        val unsent by produceState<Int?>(null, expired) { value = countUnsent(expired) }
        AlertDialog(
            onDismissRequest = { asking = false },
            confirmButton = {
                // Nobody should agree before it is known what goes.
                TextButton(onForget, enabled = unsent != null) { Text(stringResource(R.string.forget_confirm)) }
            },
            dismissButton = { TextButton({ asking = false }) { Text(stringResource(R.string.cancel)) } },
            title = { Text(stringResource(R.string.forget_title)) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                    Text(stringResource(R.string.forget_text, expired.me.name))
                    unsent?.takeIf { it > 0 }?.let {
                        Text(
                            pluralStringResource(R.plurals.forget_unsent, it, it),
                            color = MaterialTheme.colorScheme.error,
                        )
                    }
                }
            },
        )
    }
}

/** Comes before Android's own question, which speaks of finding devices nearby and not of the server. */
@Composable
internal fun LocalNetworkDialog(
    onContinue: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onContinue) { Text(stringResource(R.string.next)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
        title = { Text(stringResource(R.string.local_network_title)) },
        text = { Text(stringResource(R.string.local_network_text, stringResource(R.string.app_name))) },
    )
}

/** While the person signs in in the browser. Without [page] the browser has brought its answer. */
@Composable
internal fun BrowserPage(
    page: String?,
    onOpen: () -> Unit,
    onCancel: () -> Unit,
) {
    val app = stringResource(R.string.app_name)
    Form(stringResource(R.string.browser_title), onBack = null) {
        if (page == null) {
            Box(Modifier.fillMaxWidth().padding(vertical = 32.dp), Alignment.Center) { Progress() }
        } else {
            Text(
                stringResource(R.string.browser_text, app),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyLarge,
            )
            MainButton(stringResource(R.string.browser_open), onClick = onOpen)
            OutlinedButton(onCancel, Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
                Text(stringResource(R.string.cancel))
            }
            Text(
                stringResource(R.string.browser_address),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
            SelectionContainer { Text(page, style = MaterialTheme.typography.bodyMedium) }
        }
    }
}

@Composable
private fun ProblemText(problem: Problem?) {
    if (problem == null) return
    Text(
        problemText(problem),
        Modifier.announced(),
        color = MaterialTheme.colorScheme.error,
        style = MaterialTheme.typography.bodyLarge,
    )
}

/** What went wrong counts until the person changes what they typed. */
@Composable
private fun ClearsProblems(
    model: SignInViewModel,
    vararg fields: TextFieldState,
) {
    LaunchedEffect(model, *fields) {
        snapshotFlow { fields.map { it.text.toString() } }.drop(1).collect { model.clearProblems() }
    }
}
