package elea.android.ui.household

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.ContributionRulesRoute
import elea.android.ui.Nav
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.FirstStep
import elea.android.ui.components.GroupRow
import elea.android.ui.components.IconAction
import elea.android.ui.components.Initials
import elea.android.ui.components.Page
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Messages
import elea.android.ui.photos.Statement
import elea.android.ui.photos.rememberLabels
import elea.store.Library
import elea.store.LibraryInvitation
import elea.store.Problem
import elea.store.SharedLibrary
import kotlinx.coroutines.flow.map

/** What the page asks before it is done. */
internal enum class LibraryQuestion { CREATE, RENAME, INVITE, LEAVE }

/** Sets a value that was read apart from one that is still to be. */
private class Known<T>(
    val value: T,
)

/** The library the household shares: who is in it, and how to get in and out. */
@Composable
internal fun SharedLibraryPage(
    library: Library,
    nav: Nav,
) {
    val household = library.household
    val dealings = viewModel { Dealings<LibraryQuestion>() }
    val known by remember(household) { household.sharedLibrary.map { Known(it) } }.collectAsStateWithLifecycle(null)
    val invitations by household.invitations.collectAsStateWithLifecycle(null)
    val received by rememberReceived(library)
    val status by library.status.collectAsStateWithLifecycle()
    val labels = rememberLabels()
    val list = rememberLazyListState()
    val scroll = rememberScrollState()
    val messages = remember { SnackbarHostState() }
    Outcomes(dealings, messages)

    // Reading the store takes less than the page takes to come in.
    val shared = known?.value
    val isAlone = known != null && shared == null && received.isEmpty()
    Box(Modifier.fillMaxSize()) {
        Page(
            shared?.name ?: stringResource(R.string.library_shared),
            if (isAlone) scroll.pageScroll() else list.pageScroll(),
            onBack = nav::back,
            actions = {
                if (shared != null) {
                    IconAction(R.drawable.lucide_plus, stringResource(R.string.shared_invite_someone)) {
                        dealings.ask(LibraryQuestion.INVITE)
                    }
                }
            },
        ) { covered ->
            if (isAlone) {
                Statement(
                    R.drawable.lucide_users,
                    R.string.shared_none_title,
                    if (status.problem == Problem.OFFLINE) R.string.household_offline else R.string.shared_none_text,
                    scroll,
                    covered,
                ) {
                    FirstStep(stringResource(R.string.shared_create)) { dealings.ask(LibraryQuestion.CREATE) }
                }
            } else {
                Rows(list, covered, isOffline = status.problem == Problem.OFFLINE) {
                    if (shared == null) {
                        items(received.size, { received[it].id }) { index ->
                            val invitation = received[index]
                            InvitationCard(
                                invitation,
                                labels,
                                enabled = !dealings.busy,
                                onAccept = {
                                    dealings.send(Outcome.Done(R.string.shared_joined)) {
                                        household.accept(invitation.id)
                                    }
                                },
                                onDecline = {
                                    dealings.send(Outcome.Done(R.string.shared_declined)) {
                                        household.decline(invitation.id)
                                    }
                                },
                            )
                        }
                    } else {
                        members(library.userId, shared, invitations, labels, nav, dealings::ask)
                    }
                }
            }
        }
        Messages(library, messages, Modifier.align(Alignment.BottomCenter).safeDrawingPadding())
    }
    LibraryDialogs(dealings, household, shared, invitations.orEmpty())
}

/** The rows of a page about the household, under a word that changing them needs the server. */
@Composable
internal fun Rows(
    list: LazyListState,
    contentPadding: PaddingValues,
    isOffline: Boolean,
    content: LazyListScope.() -> Unit,
) {
    LazyColumn(Modifier.fillMaxSize(), list, contentPadding, verticalArrangement = Arrangement.spacedBy(12.dp)) {
        if (isOffline) {
            item { Paragraph(stringResource(R.string.household_offline)) }
        }
        content()
    }
}

private fun LazyListScope.members(
    me: String,
    shared: SharedLibrary,
    invitations: List<LibraryInvitation>?,
    labels: Labels,
    nav: Nav,
    onAsk: (LibraryQuestion) -> Unit,
) {
    item {
        RowGroup {
            GroupRow(
                stringResource(R.string.name),
                icon = R.drawable.lucide_pencil,
                summary = shared.name,
                leadsOn = false,
            ) { onAsk(LibraryQuestion.RENAME) }
            GroupRow(
                stringResource(R.string.rules_title),
                icon = R.drawable.lucide_list_filter,
                summary = stringResource(R.string.rules_summary),
            ) { nav.open(ContributionRulesRoute) }
        }
    }
    item {
        RowGroup(label = stringResource(R.string.shared_members)) {
            shared.members.forEach { member ->
                GroupRow(
                    member.name,
                    summary = if (member.id == me) stringResource(R.string.shared_you) else null,
                    leading = { Initials(member.name) },
                )
            }
            invitations?.forEach {
                val day = labels.dayHere(it.createdAt)
                GroupRow(
                    it.user.name,
                    summary = stringResource(R.string.shared_invited_by, it.invitedBy.name, day),
                    leading = { Initials(it.user.name) },
                    trailing = {
                        EleaIcon(R.drawable.lucide_clock, null, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    },
                )
            }
        }
    }
    if (shared.members.size == 1 && invitations?.isEmpty() == true) {
        item { FirstStep(stringResource(R.string.shared_invite_someone)) { onAsk(LibraryQuestion.INVITE) } }
    }
    item {
        RowGroup(Modifier.padding(top = 12.dp)) {
            GroupRow(
                stringResource(if (shared.members.size == 1) R.string.shared_dissolve else R.string.shared_leave),
                icon = R.drawable.lucide_log_out,
                color = MaterialTheme.colorScheme.error,
                leadsOn = false,
            ) { onAsk(LibraryQuestion.LEAVE) }
        }
    }
}
