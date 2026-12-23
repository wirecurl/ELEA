package elea.android.ui.people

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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.announced
import elea.android.ui.components.nameOf
import elea.android.ui.components.nameProblem
import elea.android.ui.photos.rememberLabels
import elea.store.Face
import elea.store.PersonSummary

/**
 * Asks who somebody is: one of the [people], or with [onName] somebody new with a name. A name somebody has already
 * leads to the question whether it is them, so that nobody becomes one with another by accident; with [merges], where
 * two become one, so does choosing somebody. While the server is [busy] nothing can be done, and the [failure] says why
 * it did not do it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PersonSheet(
    title: String,
    people: List<PersonSummary>,
    text: String?,
    face: Face?,
    initial: String,
    merges: Boolean,
    busy: Boolean,
    failure: String?,
    onPerson: (PersonSummary) -> Unit,
    onName: ((String) -> Unit)?,
    /** The user goes back from the question whether it is somebody. */
    onBack: () -> Unit,
    onDismiss: () -> Unit,
) {
    val typed = rememberTextFieldState(initial)
    // Nothing is wrong yet before the user is done.
    var tried by remember { mutableStateOf(false) }
    // Whom the answer may mean, by their ids, once the user has to say.
    var meant by rememberSaveable { mutableStateOf(emptyList<String>()) }
    val name = nameOf(typed.text)
    val submit = {
        tried = true
        val alike = people.filter { isSameName(it.person.name.orEmpty(), name) }
        if (nameProblem(name) == null) {
            if (alike.isNotEmpty()) meant = alike.map { it.person.id } else onName?.invoke(name)
        }
    }
    val choose = { chosen: PersonSummary ->
        if (merges) meant = listOf(chosen.person.id) else onPerson(chosen)
    }
    val stays by rememberUpdatedState(busy)
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true, confirmValueChange = { !stays })
    ModalBottomSheet(
        onDismiss,
        sheetState = sheet,
        containerColor = MaterialTheme.colorScheme.surfaceContainer,
    ) {
        BoxWithConstraints {
            // A phone held sideways has no room for the button beside the keyboard: it scrolls with the rest.
            val cramped = maxHeight < 320.dp
            val button: @Composable () -> Unit = {
                if (onName != null) {
                    Button(
                        submit,
                        Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 12.dp).heightIn(min = 52.dp),
                        enabled = !busy,
                    ) { Text(stringResource(R.string.person_save)) }
                }
            }
            Column {
                LazyColumn(Modifier.weight(1f, fill = false)) {
                    item {
                        Column(Modifier.padding(horizontal = 24.dp), Arrangement.spacedBy(12.dp)) {
                            Text(
                                title,
                                Modifier.semantics { heading() },
                                style = MaterialTheme.typography.titleLarge,
                            )
                            if (text != null) {
                                Text(
                                    text,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                    style = MaterialTheme.typography.bodyMedium,
                                )
                            }
                            Row(
                                Modifier.padding(bottom = 8.dp),
                                Arrangement.spacedBy(16.dp),
                                Alignment.CenterVertically,
                            ) {
                                if (face != null) FaceImage(face, Modifier.size(64.dp))
                                val problem = if (tried && onName != null) nameProblem(name) else null
                                NameField(
                                    typed,
                                    onName != null,
                                    // Without a name yet, the people to choose from come before the keyboard.
                                    startsTyping = initial.isNotEmpty(),
                                    problem?.let { stringResource(it) },
                                    submit,
                                )
                            }
                        }
                    }
                    val shown = people.matching(typed.text)
                    items(shown, key = { it.person.id }) { PersonRow(it, enabled = !busy) { choose(it) } }
                    if (shown.isEmpty() && onName == null) {
                        item {
                            val none = if (people.isEmpty()) R.string.person_nobody_else else R.string.person_none_found
                            Text(
                                stringResource(none),
                                Modifier.padding(horizontal = 24.dp, vertical = 16.dp),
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
    val same = people.filter { it.person.id in meant }
    if (same.isNotEmpty()) {
        val isChosen =
            !isSameName(
                same
                    .first()
                    .person.name
                    .orEmpty(),
                name,
            )
        SameDialog(
            same,
            busy,
            failure,
            onSame = onPerson,
            onOther = if (onName == null || isChosen) null else ({ onName(name) }),
            onBack = {
                meant = emptyList()
                onBack()
            },
        )
    }
}

@Composable
private fun NameField(
    typed: TextFieldState,
    takesNames: Boolean,
    startsTyping: Boolean,
    problem: String?,
    onSubmit: () -> Unit,
) {
    val focus = remember { FocusRequester() }
    LaunchedEffect(focus) { if (startsTyping) focus.requestFocus() }
    OutlinedTextField(
        typed,
        Modifier.fillMaxWidth().focusRequester(focus),
        label = {
            Text(stringResource(if (takesNames) R.string.person_name_or_person else R.string.person_find))
        },
        supportingText = problem?.let { { Text(it, Modifier.announced()) } },
        isError = problem != null,
        keyboardOptions = KeyboardOptions(KeyboardCapitalization.Words, imeAction = ImeAction.Done),
        onKeyboardAction = { onSubmit() },
        lineLimits = TextFieldLineLimits.SingleLine,
        shape = MaterialTheme.shapes.large,
    )
}

/** One of the people to choose from. */
@Composable
private fun PersonRow(
    summary: PersonSummary,
    enabled: Boolean,
    onClick: () -> Unit,
) = Row(
    Modifier
        .fillMaxWidth()
        .clickable(enabled, role = Role.Button, onClick = onClick)
        .heightIn(min = 60.dp)
        .padding(horizontal = 24.dp, vertical = 6.dp),
    Arrangement.spacedBy(16.dp),
    Alignment.CenterVertically,
) {
    FaceImage(summary.face, Modifier.size(44.dp))
    NameAndCount(summary)
}

@Composable
internal fun NameAndCount(summary: PersonSummary) =
    Column {
        Text(
            summary.person.label(),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.titleMedium,
        )
        Text(
            summary.count(rememberLabels()),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
    }

/** Asks whether one of [people] is meant, or with [onOther] somebody else who only has the same name. */
@Composable
private fun SameDialog(
    people: List<PersonSummary>,
    busy: Boolean,
    failure: String?,
    onSame: (PersonSummary) -> Unit,
    onOther: (() -> Unit)?,
    onBack: () -> Unit,
) = AlertDialog(
    onDismissRequest = { if (!busy) onBack() },
    title = { Text(stringResource(R.string.person_same_title, people.first().person.label())) },
    text = {
        Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(16.dp)) {
            Text(stringResource(R.string.person_same_text))
            people.forEach {
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(16.dp), Alignment.CenterVertically) {
                    FaceImage(it.face, Modifier.size(56.dp))
                    Column {
                        NameAndCount(it)
                        Button({ onSame(it) }, Modifier.padding(top = 4.dp), enabled = !busy) {
                            Text(stringResource(R.string.person_same_yes))
                        }
                    }
                }
            }
            if (failure != null) {
                Text(failure, Modifier.announced(), color = MaterialTheme.colorScheme.error)
            }
        }
    },
    confirmButton = {
        if (onOther != null) {
            TextButton(onOther, enabled = !busy) { Text(stringResource(R.string.person_same_no)) }
        }
    },
    dismissButton = { TextButton(onBack, enabled = !busy) { Text(stringResource(R.string.back)) } },
)
