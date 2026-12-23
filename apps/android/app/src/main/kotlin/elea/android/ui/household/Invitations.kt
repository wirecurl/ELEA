package elea.android.ui.household

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.components.GroupRow
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.photos.Labels
import elea.store.Library
import elea.store.LibraryInvitation
import kotlinx.coroutines.flow.combine

/** The invitations into the shared library that wait for the user's answer. */
@Composable
internal fun rememberReceived(library: Library): State<List<LibraryInvitation>> =
    remember(library) {
        library.household.invitations.combine(library.hasSharedLibrary) { all, isMember ->
            all.orEmpty().filter { !isMember && it.user.id == library.userId }
        }
    }.collectAsStateWithLifecycle(emptyList())

/** Leads to the page that answers [invitations], on pages about something else; nothing without any. */
@Composable
internal fun InvitationRow(
    invitations: List<LibraryInvitation>,
    modifier: Modifier = Modifier,
    onOpen: () -> Unit,
) {
    val first = invitations.firstOrNull() ?: return
    RowGroup(modifier) {
        GroupRow(
            stringResource(R.string.invitation),
            icon = R.drawable.lucide_mail,
            summary = stringResource(R.string.invitation_from, first.invitedBy.name),
            onClick = onOpen,
        )
    }
}

/** An invitation with what it means and the answers to it. */
@Composable
internal fun InvitationCard(
    invitation: LibraryInvitation,
    labels: Labels,
    enabled: Boolean,
    onAccept: () -> Unit,
    onDecline: () -> Unit,
) {
    Readable {
        Surface(
            Modifier.fillMaxWidth().padding(horizontal = 12.dp),
            shape = MaterialTheme.shapes.extraLarge,
            color = MaterialTheme.colorScheme.surfaceContainer,
        ) {
            Column(Modifier.padding(20.dp), Arrangement.spacedBy(12.dp)) {
                Text(
                    stringResource(R.string.invitation_from, invitation.invitedBy.name),
                    style = MaterialTheme.typography.titleMedium,
                )
                Text(
                    stringResource(R.string.invitation_text, labels.dayHere(invitation.createdAt)),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                )
                FlowRow(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                    Button(onAccept, enabled = enabled) { Text(stringResource(R.string.invitation_accept)) }
                    OutlinedButton(onDecline, enabled = enabled) { Text(stringResource(R.string.invitation_decline)) }
                }
            }
        }
    }
}
