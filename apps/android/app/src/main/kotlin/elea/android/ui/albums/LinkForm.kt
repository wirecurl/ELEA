package elea.android.ui.albums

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
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedSecureTextField
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.autofill.ContentType
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentType
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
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
import elea.store.AlbumLink
import elea.store.Library
import elea.store.LinkAccess
import java.time.LocalDate
import java.time.ZoneId
import java.time.ZonedDateTime

/** What a user fills in for a link: what the [saved] one is now, or what is suggested for a new one. */
@Composable
internal fun LinkForm(
    form: LinkFormModel<*, *>,
    saved: AlbumLink?,
    isSmart: Boolean,
    guestsMayAdd: Boolean?,
    nav: Nav,
    onSubmit: (LinkDraft) -> Unit,
) {
    val zone = ZoneId.systemDefault()
    val savedDay = saved?.lastDay(zone)
    val label = rememberTextFieldState(saved?.label.orEmpty())
    var access by rememberSaveable { mutableStateOf(saved?.access ?: LinkAccess.VIEW) }
    var expires by rememberSaveable { mutableStateOf(saved == null || savedDay != null) }
    var lastDay by rememberSaveable { mutableStateOf(savedDay ?: suggestedLastDay(LocalDate.now())) }
    var protects by rememberSaveable { mutableStateOf(saved?.hasPassword == true) }
    var allowsDownloads by rememberSaveable { mutableStateOf(saved?.allowDownloads == true) }
    // Nothing is wrong yet before the user is done.
    var tried by rememberSaveable { mutableStateOf(false) }
    var confirms by rememberSaveable { mutableStateOf(false) }

    val draft = LinkDraft(label.text, expires, lastDay, protects, form.password.text, allowsDownloads, access)
    val errors = if (tried) draft.errors(LocalDate.now(), zone, saved) else LinkErrors()
    val submit = {
        tried = true
        when {
            !draft.errors(LocalDate.now(), zone, saved).none -> {}

            // Whoever has a link already sees the photos to come.
            isSmart && saved == null -> {
                confirms = true
            }

            else -> {
                onSubmit(draft)
            }
        }
    }
    if (confirms) {
        FuturePhotosDialog(
            stringResource(R.string.smart_confirm_link),
            stringResource(R.string.link_create),
            onConfirm = {
                confirms = false
                onSubmit(draft)
            },
            onDismiss = { confirms = false },
        )
    }
    // What is changed while the server has not answered would not be part of what was sent.
    val enabled = !form.busy
    Form(stringResource(if (saved == null) R.string.link_new else R.string.link_edit_title), nav::back) {
        OutlinedTextField(
            label,
            Modifier.fillMaxWidth(),
            readOnly = !enabled,
            label = { Text(stringResource(R.string.link_label)) },
            supportingText = { Hint(errors.label, R.string.link_label_text) },
            isError = errors.label != null,
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
            lineLimits = TextFieldLineLimits.SingleLine,
            shape = MaterialTheme.shapes.large,
        )
        // Nobody adds to an album that fills itself.
        if (!isSmart) Access(access, saved?.access, guestsMayAdd, enabled) { access = it }
        Toggle(stringResource(R.string.link_expires_toggle), expires, { expires = it }, enabled) {
            val hasEnded = lastDay == savedDay && saved.stateAt(ZonedDateTime.now()) == LinkState.EXPIRED
            val hint =
                when {
                    saved == null -> R.string.link_expiry_suggested
                    hasEnded -> R.string.link_expiry_over
                    else -> R.string.link_expiry_text
                }
            LastDay(lastDay, errors.lastDay, hint, enabled) { lastDay = it }
        }
        Toggle(stringResource(R.string.link_password_toggle), protects, { protects = it }, enabled) {
            val hint = if (saved?.hasPassword == true) R.string.link_password_keep else R.string.link_password_text
            Password(form.password, errors.password, hint, enabled, submit)
        }
        if (access.shows) {
            Toggle(
                stringResource(R.string.link_downloads_toggle),
                allowsDownloads,
                { allowsDownloads = it },
                enabled,
                text = stringResource(R.string.link_downloads_text),
            )
        }
        form.failure?.let { LinkProblem(it) }
        val action = stringResource(if (saved == null) R.string.link_create else R.string.save)
        MainButton(action, busy = form.busy, onClick = submit)
    }
}

/**
 * What whoever has the link can do. Adding can be chosen unless the server is known to refuse it; a link may keep what
 * it was [saved] with.
 */
@Composable
private fun Access(
    access: LinkAccess,
    saved: LinkAccess?,
    guestsMayAdd: Boolean?,
    enabled: Boolean,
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
                    canBeChosen = !it.adds || it == saved || guestsMayAdd != false,
                )
            }
        ChoiceRows(choices, access, enabled = enabled, onChoose = onChange)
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
    enabled: Boolean,
    text: String? = null,
    details: @Composable ColumnScope.() -> Unit = {},
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            Modifier
                .fillMaxWidth()
                .toggleable(on, enabled, Role.Switch, onValueChange = onChange)
                .heightIn(min = 48.dp),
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
            Switch(on, onCheckedChange = null, enabled = enabled)
        }
        if (on) details()
    }
}

@Composable
private fun LastDay(
    day: LocalDate,
    error: Int?,
    hint: Int,
    enabled: Boolean,
    onPick: (LocalDate) -> Unit,
) {
    val labels = rememberLabels()
    var picking by rememberSaveable { mutableStateOf(false) }
    OutlinedButton({ picking = true }, Modifier.heightIn(min = 52.dp), enabled) {
        EleaIcon(R.drawable.lucide_calendar, null, size = 20.dp)
        Text(labels.day(day.toEpochMillis()), Modifier.padding(start = 10.dp))
    }
    Text(
        stringResource(error ?: hint),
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
    hint: Int,
    enabled: Boolean,
    onSubmit: () -> Unit,
) {
    OutlinedSecureTextField(
        password,
        Modifier.fillMaxWidth().semantics { contentType = ContentType.NewPassword },
        enabled,
        label = { Text(stringResource(R.string.password)) },
        supportingText = { Hint(error, hint) },
        isError = error != null,
        keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Password, imeAction = ImeAction.Done),
        onKeyboardAction = { onSubmit() },
        shape = MaterialTheme.shapes.large,
    )
}
