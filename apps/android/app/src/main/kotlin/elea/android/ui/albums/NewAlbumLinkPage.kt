package elea.android.ui.albums

import android.content.ClipData
import android.content.ClipDescription
import android.content.Context
import android.content.Intent
import android.os.PersistableBundle
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.platform.ClipEntry
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Form
import elea.android.ui.components.MainButton
import elea.android.ui.components.announced
import elea.android.ui.photos.rememberLabels
import elea.store.Library
import kotlinx.coroutines.launch
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZoneOffset

/** Makes a link to the album with this id, and shows its address, which nobody can look up later. */
@Composable
fun NewAlbumLinkPage(
    library: Library,
    album: String,
    nav: Nav,
) {
    val model = viewModel { NewAlbumLinkModel { library.createAlbumLink(album, it) } }
    val address = model.address
    if (address == null) LinkForm(model, nav) else CreatedLink(address, nav)
}

@Composable
private fun LinkForm(
    model: NewAlbumLinkModel,
    nav: Nav,
) {
    val label = rememberTextFieldState()
    var expires by rememberSaveable { mutableStateOf(false) }
    var lastDay by rememberSaveable { mutableStateOf<LocalDate?>(null) }
    var protects by rememberSaveable { mutableStateOf(false) }
    var allowsDownloads by rememberSaveable { mutableStateOf(false) }
    // Nothing is wrong yet before the user is done.
    var tried by rememberSaveable { mutableStateOf(false) }

    val draft = LinkDraft(label.text, expires, lastDay, protects, model.password.text, allowsDownloads)
    val errors = if (tried) draft.errors(LocalDate.now()) else LinkErrors()
    val submit = {
        tried = true
        if (draft.errors(LocalDate.now()).none) model.create(draft.link(ZoneId.systemDefault()))
    }
    Form(stringResource(R.string.link_new), nav::back) {
        OutlinedTextField(
            label,
            Modifier.fillMaxWidth(),
            readOnly = model.busy,
            label = { Text(stringResource(R.string.link_label)) },
            supportingText = { Hint(errors.label, R.string.link_label_text) },
            isError = errors.label != null,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
            lineLimits = TextFieldLineLimits.SingleLine,
            shape = MaterialTheme.shapes.large,
        )
        Toggle(stringResource(R.string.link_expires_toggle), expires, { expires = it }) {
            LastDay(lastDay, errors.lastDay) { lastDay = it }
        }
        Toggle(stringResource(R.string.link_password_toggle), protects, { protects = it }) {
            Password(model.password, errors.password, submit)
        }
        Toggle(
            stringResource(R.string.link_downloads_toggle),
            allowsDownloads,
            { allowsDownloads = it },
            text = stringResource(R.string.link_downloads_text),
        )
        model.failure?.let { LinkProblem(it) }
        MainButton(stringResource(R.string.link_create), busy = model.busy, onClick = submit)
    }
}

/** What is wrong with a field, else what it is for. */
@Composable
private fun Hint(
    error: Int?,
    text: Int,
) {
    if (error == null) Text(stringResource(text)) else Text(stringResource(error), Modifier.announced())
}

@Composable
private fun Toggle(
    title: String,
    on: Boolean,
    onChange: (Boolean) -> Unit,
    text: String? = null,
    details: @Composable ColumnScope.() -> Unit = {},
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = onChange).heightIn(min = 48.dp),
            Arrangement.spacedBy(16.dp),
            Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                text?.let {
                    Text(
                        it,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
            Switch(on, onCheckedChange = null)
        }
        if (on) details()
    }
}

@Composable
private fun LastDay(
    day: LocalDate?,
    error: Int?,
    onPick: (LocalDate) -> Unit,
) {
    val labels = rememberLabels()
    var picking by rememberSaveable { mutableStateOf(false) }
    OutlinedButton({ picking = true }, Modifier.heightIn(min = 52.dp)) {
        EleaIcon(R.drawable.lucide_calendar, null, size = 20.dp)
        Text(
            day?.let { labels.day(it.toEpochMillis()) } ?: stringResource(R.string.link_expiry_pick),
            Modifier.padding(start = 10.dp),
        )
    }
    Text(
        stringResource(error ?: R.string.link_expiry_text),
        if (error == null) Modifier else Modifier.announced(),
        color = MaterialTheme.colorScheme.run { if (error == null) onSurfaceVariant else this.error },
        style = MaterialTheme.typography.bodySmall,
    )
    if (picking) DayDialog(day, onPick, onDismiss = { picking = false })
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DayDialog(
    day: LocalDate?,
    onPick: (LocalDate) -> Unit,
    onDismiss: () -> Unit,
) {
    val today = remember { LocalDate.now() }
    val state =
        rememberDatePickerState(
            initialSelectedDateMillis = day?.toEpochMillis(),
            yearRange = today.year..today.year + 20,
            selectableDates =
                object : SelectableDates {
                    override fun isSelectableDate(utcTimeMillis: Long) = utcTimeMillis >= today.toEpochMillis()
                },
        )
    val picked = state.selectedDateMillis
    DatePickerDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                {
                    if (picked != null) onPick(Instant.ofEpochMilli(picked).atOffset(ZoneOffset.UTC).toLocalDate())
                    onDismiss()
                },
                enabled = picked != null,
            ) { Text(stringResource(R.string.done)) }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    ) {
        DatePicker(
            state,
            // A phone held sideways has too little height for a month.
            Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()),
            // Material's German headline does not fit its line, and the month shows the day anyway.
            title = null,
            headline = null,
            showModeToggle = false,
        )
    }
}

/** The start of the day as if the user were at UTC, which is how the picker and the labels count. */
private fun LocalDate.toEpochMillis(): Long = atStartOfDay().toInstant(ZoneOffset.UTC).toEpochMilli()

@Composable
private fun Password(
    password: TextFieldState,
    error: Int?,
    onSubmit: () -> Unit,
) {
    OutlinedSecureTextField(
        password,
        Modifier.fillMaxWidth().semantics { contentType = ContentType.NewPassword },
        label = { Text(stringResource(R.string.password)) },
        supportingText = { Hint(error, R.string.link_password_text) },
        isError = error != null,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
        onKeyboardAction = { onSubmit() },
        shape = MaterialTheme.shapes.large,
    )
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
            SelectionContainer {
                Text(address, Modifier.padding(16.dp), style = MaterialTheme.typography.bodyLarge)
            }
        }
        MainButton(stringResource(R.string.link_send)) { context.share(address) }
        OutlinedButton(
            {
                scope.launch {
                    clipboard.setClipEntry(ClipEntry(secret(address)))
                    copied = true
                }
            },
            Modifier.fillMaxWidth().heightIn(min = 52.dp),
        ) {
            EleaIcon(if (copied) R.drawable.lucide_check else R.drawable.lucide_copy, null, size = 20.dp)
            Text(
                stringResource(if (copied) R.string.link_copied else R.string.link_copy),
                Modifier.padding(start = 10.dp),
            )
        }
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
