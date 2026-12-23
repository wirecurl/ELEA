package elea.android.ui.household

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceRows
import elea.android.ui.components.NameDialog
import elea.android.ui.components.Progress
import elea.store.Household
import elea.store.Keep
import elea.store.LibraryInvitation
import elea.store.SharedLibrary

/** Asks the open question of [dealings] about the library, which is null while the user is in none. */
@Composable
internal fun LibraryDialogs(
    dealings: Dealings<LibraryQuestion>,
    household: Household,
    shared: SharedLibrary?,
    invitations: List<LibraryInvitation>,
) {
    val question = dealings.question ?: return
    if (question == LibraryQuestion.CREATE) {
        NameDialog(
            stringResource(R.string.shared_create),
            stringResource(R.string.shared_create_submit),
            onConfirm = { name ->
                dealings.send(Outcome.Done(R.string.shared_created, name)) { household.create(name) }
            },
            onDismiss = dealings::dismiss,
            busy = dealings.busy,
            failure = dealings.failure?.text(LocalResources.current),
        )
        return
    }
    // Someone who left on another device is not asked about it any more.
    if (shared == null) return LaunchedEffect(dealings.busy) { dealings.dismiss() }
    when (question) {
        LibraryQuestion.CREATE -> {}

        LibraryQuestion.RENAME -> {
            NameDialog(
                stringResource(R.string.shared_rename_title),
                stringResource(R.string.shared_rename),
                onConfirm = { name -> dealings.send { household.rename(name) } },
                onDismiss = dealings::dismiss,
                initial = shared.name,
                busy = dealings.busy,
                failure = dealings.failure?.text(LocalResources.current),
            )
        }

        LibraryQuestion.INVITE -> {
            InviteDialog(dealings, household, shared, invitations)
        }

        LibraryQuestion.LEAVE -> {
            LeaveDialog(dealings, household, shared)
        }
    }
}

/** A question whose answer goes to the server: it stays until that is done, and says why it was not. */
@Composable
internal fun ServerDialog(
    title: String,
    confirm: String,
    dealings: Dealings<*>,
    canConfirm: Boolean = true,
    onConfirm: () -> Unit,
    content: @Composable () -> Unit,
) {
    AlertDialog(
        onDismissRequest = dealings::dismiss,
        title = { Text(title) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                content()
                dealings.failure?.let { FailureText(it) }
            }
        },
        confirmButton = { TextButton(onConfirm, enabled = canConfirm && !dealings.busy) { Text(confirm) } },
        dismissButton = {
            TextButton(dealings::dismiss, enabled = !dealings.busy) { Text(stringResource(R.string.cancel)) }
        },
    )
}

/** Asks whom to invite, of those who are neither in the library nor invited. Nobody can take an invitation back. */
@Composable
private fun InviteDialog(
    dealings: Dealings<LibraryQuestion>,
    household: Household,
    shared: SharedLibrary,
    invitations: List<LibraryInvitation>,
) {
    val people = viewModel { Asked(household::people) }
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    // Asked for whenever the dialog opens.
    LaunchedEffect(people) { people.load() }
    val taken = (shared.members.map { it.id } + invitations.map { it.user.id }).toSet()
    val free = people.value?.filterNot { it.id in taken }
    val person = free?.firstOrNull { it.id == chosen }
    ServerDialog(
        stringResource(R.string.shared_invite_someone),
        stringResource(R.string.shared_invite),
        dealings,
        canConfirm = person != null,
        onConfirm = {
            if (person != null) {
                dealings.send(Outcome.Done(R.string.shared_invite_sent, person.name)) { household.invite(person.id) }
            }
        },
    ) {
        val failure = people.failure
        when {
            free == null && failure != null -> {
                FailureText(failure)
            }

            free == null -> {
                Progress()
            }

            free.isEmpty() -> {
                Text(stringResource(R.string.shared_invite_nobody))
            }

            else -> {
                Text(stringResource(R.string.shared_invite_hint))
                ChoiceRows(free.map { Choice(it.id, it.name) }, chosen, enabled = !dealings.busy) { chosen = it }
            }
        }
    }
}

/** Asks what the user keeps when they leave. The last member keeps all there is, since nobody else would. */
@Composable
private fun LeaveDialog(
    dealings: Dealings<LibraryQuestion>,
    household: Household,
    shared: SharedLibrary,
) {
    val isLast = shared.members.size == 1
    var keep by rememberSaveable { mutableStateOf(Keep.EVERYTHING) }
    ServerDialog(
        stringResource(if (isLast) R.string.shared_dissolve_title else R.string.shared_leave_title, shared.name),
        stringResource(if (isLast) R.string.shared_dissolve else R.string.shared_leave),
        dealings,
        onConfirm = {
            dealings.send(Outcome.Done(if (isLast) R.string.shared_dissolved else R.string.shared_left)) {
                household.leave(if (isLast) Keep.EVERYTHING else keep)
            }
        },
    ) {
        if (isLast) {
            Text(stringResource(R.string.shared_leave_last))
        } else {
            Text(stringResource(R.string.shared_leave_text))
            Text(stringResource(R.string.shared_keep), style = MaterialTheme.typography.titleSmall)
            ChoiceRows(
                listOf(
                    Choice(
                        Keep.EVERYTHING,
                        stringResource(R.string.shared_keep_everything),
                        stringResource(R.string.shared_keep_everything_text),
                    ),
                    Choice(
                        Keep.MINE,
                        stringResource(R.string.shared_keep_mine),
                        stringResource(R.string.shared_keep_mine_text),
                    ),
                ),
                keep,
                enabled = !dealings.busy,
            ) { keep = it }
        }
    }
}
