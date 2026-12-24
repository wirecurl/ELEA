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
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceRows
import elea.android.ui.components.DayDialog
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Form
import elea.android.ui.components.MainButton
import elea.android.ui.components.announced
import elea.android.ui.components.toEpochMillis
import elea.android.ui.household.Asked
import elea.android.ui.photos.rememberLabels
import elea.store.Library
import elea.store.LinkAccess
import kotlinx.coroutines.launch
import java.time.LocalDate
import java.time.ZoneId

/** Makes a link to the album with this id, and shows its address, which nobody can look up later. */
@Composable
fun NewAlbumLinkPage(
    albums: Albums,
    album: String,
    nav: Nav,
) {
    val library = albums.library
    val model = viewModel { NewAlbumLinkModel { library.createAlbumLink(album, it) } }
    val all by albums.all.collectAsStateWithLifecycle()
    val isSmart = all?.firstOrNull { it.id == album }?.isSmart == true
    val guestsMayAdd = rememberGuestsMayAdd(library)
    val address = model.address
    if (address == null) LinkForm(model, isSmart, guestsMayAdd, nav) else CreatedLink(address, nav)
}

@Composable
private fun LinkForm(
    model: NewAlbumLinkModel,
    isSmart: Boolean,
    guestsMayAdd: Boolean?,
    nav: Nav,
) {
    val label = rememberTextFieldState()
    var access by rememberSaveable { mutableStateOf(LinkAccess.VIEW) }
    var expires by rememberSaveable { mutableStateOf(true) }
    var lastDay by rememberSaveable { mutableStateOf(suggestedLastDay(LocalDate.now())) }
    var protects by rememberSaveable { mutableStateOf(false) }
    var allowsDownloads by rememberSaveable { mutableStateOf(false) }
    // Nothing is wrong yet before the user is done.
    var tried by rememberSaveable { mutableStateOf(false) }
    var confirms by rememberSaveable { mutableStateOf(false) }

    val draft = LinkDraft(label.text, expires, lastDay, protects, model.password.text, allowsDownloads, access)
    val errors = if (tried) draft.errors(LocalDate.now()) else LinkErrors()
    val submit = {
        tried = true
        when {
            !draft.errors(LocalDate.now()).none -> {}

            isSmart -> {
                confirms = true
            }

            else -> {
                model.create(draft.link(ZoneId.systemDefault()))
            }
        }
    }
    if (confirms) {
        FuturePhotosDialog(
            stringResource(R.string.smart_confirm_link),
            stringResource(R.string.link_create),
            onConfirm = {
                confirms = false
                model.create(draft.link(ZoneId.systemDefault(), acceptsFuturePhotos = true))
            },
            onDismiss = { confirms = false },
        )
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
        // Nobody adds to an album that fills itself.
        if (!isSmart) Access(access, guestsMayAdd) { access = it }
        Toggle(stringResource(R.string.link_expires_toggle), expires, { expires = it }) {
            LastDay(lastDay, errors.lastDay) { lastDay = it }
        }
        Toggle(stringResource(R.string.link_password_toggle), protects, { protects = it }) {
            Password(model.password, errors.password, submit)
        }
        if (access.shows) {
            Toggle(
                stringResource(R.string.link_downloads_toggle),
                allowsDownloads,
                { allowsDownloads = it },
                text = stringResource(R.string.link_downloads_text),
            )
        }
        model.failure?.let { LinkProblem(it) }
        MainButton(stringResource(R.string.link_create), busy = model.busy, onClick = submit)
    }
}

/** What whoever has the link can do. Adding can only be chosen unless the server is known to refuse it. */
@Composable
private fun Access(
    access: LinkAccess,
    guestsMayAdd: Boolean?,
    onChange: (LinkAccess) -> Unit,
) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Text(
            stringResource(R.string.link_access),
            Modifier.semantics { heading() },
            style = MaterialTheme.typography.titleMedium,
        )
        val choices =
            LinkAccess.entries.map {
                Choice(
                    it,
                    stringResource(it.title),
                    stringResource(it.text),
                    canBeChosen = !it.adds || guestsMayAdd != false,
                )
            }
        ChoiceRows(choices, access, onChoose = onChange)
        if (guestsMayAdd == false) GuestsDisabled()
    }
}

/** Whether the server lets guests add photos through links; null as long as it has not said so. */
@Composable
internal fun rememberGuestsMayAdd(library: Library): Boolean? {
    val told = viewModel(key = "guests") { Asked { library.guestsMayAdd() } }
    LaunchedEffect(told) { told.load() }
    return told.value
}

/** Says that nobody can add through a link, whatever it is for. */
@Composable
internal fun GuestsDisabled() =
    Text(
        stringResource(R.string.link_guests_disabled),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyMedium,
    )

private val LinkAccess.title: Int
    get() =
        when (this) {
            LinkAccess.VIEW -> R.string.link_access_view
            LinkAccess.VIEW_AND_ADD -> R.string.link_access_both
            LinkAccess.ADD -> R.string.link_access_add
        }

private val LinkAccess.text: Int
    get() =
        when (this) {
            LinkAccess.VIEW -> R.string.link_access_view_text
            LinkAccess.VIEW_AND_ADD -> R.string.link_access_both_text
            LinkAccess.ADD -> R.string.link_access_add_text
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
    day: LocalDate,
    error: Int?,
    onPick: (LocalDate) -> Unit,
) {
    val labels = rememberLabels()
    var picking by rememberSaveable { mutableStateOf(false) }
    OutlinedButton({ picking = true }, Modifier.heightIn(min = 52.dp)) {
        EleaIcon(R.drawable.lucide_calendar, null, size = 20.dp)
        Text(labels.day(day.toEpochMillis()), Modifier.padding(start = 10.dp))
    }
    Text(
        stringResource(error ?: R.string.link_expiry_text),
        if (error == null) Modifier else Modifier.announced(),
        color = MaterialTheme.colorScheme.run { if (error == null) onSurfaceVariant else this.error },
        style = MaterialTheme.typography.bodySmall,
    )
    if (picking) {
        val today = remember { LocalDate.now() }
        DayDialog(day, today..today.plusYears(20), onPick, onDismiss = { picking = false })
    }
}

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
