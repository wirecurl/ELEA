package elea.android.ui.albums

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceRows
import elea.android.ui.components.FirstStep
import elea.android.ui.components.GroupRow
import elea.android.ui.components.IconAction
import elea.android.ui.components.Initials
import elea.android.ui.components.Page
import elea.android.ui.components.Progress
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.SwitchRow
import elea.android.ui.components.pageScroll
import elea.android.ui.household.Asked
import elea.android.ui.household.Dealings
import elea.android.ui.household.FailureText
import elea.android.ui.household.Outcome
import elea.android.ui.household.Outcomes
import elea.android.ui.household.Rows
import elea.android.ui.household.ServerDialog
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Messages
import elea.android.ui.photos.rememberLabels
import elea.store.AlbumMember
import elea.store.AlbumRole
import elea.store.AlbumSharing
import elea.store.Library
import elea.store.Problem

/** What the page asks before it is done. */
private sealed interface MemberQuestion {
    data object Add : MemberQuestion

    data class Change(
        val member: AlbumMember,
    ) : MemberQuestion

    data class Remove(
        val member: AlbumMember,
    ) : MemberQuestion
}

/** Whom an [album] is shared with: its owner decides, everybody in it sees. */
@Composable
internal fun AlbumMembersPage(
    albums: Albums,
    album: String,
    nav: Nav,
) {
    val library = albums.library
    val all by albums.all.collectAsStateWithLifecycle()
    val shown = all?.firstOrNull { it.id == album }
    val isOwner = shown?.role == AlbumRole.OWNER
    val isSmart = shown?.isSmart == true
    val model = viewModel { Asked { library.albumMembers.of(album) } }
    val dealings = viewModel { Dealings<MemberQuestion>() }
    val isBlocked = rememberSharingBlocked(library, album, isSmart && isOwner)
    val status by library.status.collectAsStateWithLifecycle()
    val labels = rememberLabels()
    val list = rememberLazyListState()
    val messages = remember { SnackbarHostState() }
    Outcomes(dealings, messages)
    LaunchedEffect(model) { model.load() }

    Box(Modifier.fillMaxSize()) {
        val title = if (isOwner) R.string.sharing_title else R.string.sharing_members_title
        val canAdd = isOwner && !isBlocked
        val add = { dealings.ask(MemberQuestion.Add) }
        Page(
            stringResource(title, shown?.name.orEmpty()),
            list.pageScroll(),
            onBack = nav::back,
            actions = {
                if (canAdd && model.value != null) {
                    IconAction(R.drawable.lucide_plus, stringResource(R.string.sharing_add), onClick = add)
                }
            },
        ) { covered ->
            Rows(list, covered, isOffline = status.problem == Problem.OFFLINE) {
                if (isOwner) {
                    item { Explanation(stringResource(R.string.sharing_text)) }
                    if (isSmart) {
                        item { Readable(Modifier.padding(horizontal = 12.dp)) { SmartSharingNote(isBlocked) } }
                    }
                }
                val sharing = model.value
                val failure = model.failure
                if (sharing != null) {
                    people(sharing, library.userId, isOwner, isSmart, labels, dealings::ask)
                    if (sharing.members.isEmpty()) {
                        item { Explanation(stringResource(R.string.sharing_empty)) }
                        if (canAdd) item { FirstStep(stringResource(R.string.sharing_add), add) }
                    }
                    downloads(sharing, isOwner, isSmart) { allow ->
                        dealings.send { model.set(library.albumMembers.allowDownloads(album, allow)) }
                    }
                } else if (failure != null) {
                    item {
                        Readable(Modifier.padding(horizontal = 20.dp)) {
                            FailureText(failure)
                        }
                    }
                    item {
                        Readable(Modifier.padding(horizontal = 20.dp)) {
                            OutlinedButton(model::load, Modifier.fillMaxWidth()) {
                                Text(stringResource(R.string.try_again))
                            }
                        }
                    }
                } else {
                    item { Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), Alignment.Center) { Progress() } }
                }
            }
        }
        Messages(library, messages, Modifier.align(Alignment.BottomCenter).safeDrawingPadding())
    }
    val sharing = model.value ?: return
    when (val question = dealings.question) {
        null -> {}

        MemberQuestion.Add -> {
            AddDialog(library, album, sharing, isSmart, dealings, model::set)
        }

        is MemberQuestion.Change -> {
            RoleDialog(library, album, question.member, dealings, model::set)
        }

        is MemberQuestion.Remove -> {
            RemoveDialog(library, album, question.member, labels, dealings) {
                model.set(sharing.copy(members = sharing.members.filterNot { it.user == question.member.user }))
            }
        }
    }
}

@Composable
private fun Explanation(text: String) {
    Readable(Modifier.padding(horizontal = 20.dp)) {
        Text(
            text,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyLarge,
        )
    }
}

private fun LazyListScope.people(
    sharing: AlbumSharing,
    me: String,
    isOwner: Boolean,
    isSmart: Boolean,
    labels: Labels,
    onAsk: (MemberQuestion) -> Unit,
) {
    item {
        RowGroup(label = stringResource(R.string.sharing_people)) {
            val owner = sharing.owner
            GroupRow(
                owner.name,
                summary = summary(stringResource(R.string.sharing_owner), isMe = owner.id == me),
                leading = { Initials(owner.name) },
            )
            sharing.members.forEach { member ->
                val name = member.user.name
                val role = stringResource(role(member.canAdd))
                val added =
                    labels.count(R.plurals.sharing_contributed, member.assetCount).takeIf { member.assetCount > 0 }
                GroupRow(
                    name,
                    summary = summary(role, added, isMe = member.user.id == me),
                    leading = { Initials(name) },
                    trailing = {
                        if (isOwner) {
                            IconAction(R.drawable.lucide_x, stringResource(R.string.sharing_remove_label, name)) {
                                onAsk(MemberQuestion.Remove(member))
                            }
                        }
                    },
                    leadsOn = false,
                    // Nobody can add to an album that fills itself.
                    onClick = { onAsk(MemberQuestion.Change(member)) }.takeIf { isOwner && !isSmart },
                )
            }
        }
    }
}

@Composable
private fun summary(
    vararg parts: String?,
    isMe: Boolean,
): String =
    (listOfNotNull(stringResource(R.string.shared_you).takeIf { isMe }) + parts.filterNotNull()).joinToString(" · ")

private fun role(canAdd: Boolean): Int = if (canAdd) R.string.sharing_role_contributor else R.string.sharing_role_viewer

private fun LazyListScope.downloads(
    sharing: AlbumSharing,
    isOwner: Boolean,
    isSmart: Boolean,
    onAllow: (Boolean) -> Unit,
) {
    item {
        if (isOwner) {
            RowGroup(Modifier.padding(top = 12.dp)) {
                SwitchRow(
                    stringResource(R.string.sharing_downloads),
                    sharing.allowDownloads,
                    summary =
                        stringResource(if (isSmart) R.string.smart_downloads_text else R.string.sharing_downloads_text),
                    onChange = onAllow,
                )
            }
        } else {
            val text = if (sharing.allowDownloads) R.string.sharing_downloads_on else R.string.sharing_downloads_off
            Explanation(stringResource(text))
        }
    }
}

@Composable
private fun RoleChoice(
    canAdd: Boolean,
    enabled: Boolean,
    onChoose: (Boolean) -> Unit,
) {
    val choices = listOf(false, true).map { Choice(it, stringResource(role(it))) }
    ChoiceRows(choices, canAdd, enabled = enabled, onChoose = onChoose)
}

/** Asks whom to share with, of those who do not see the album yet, and what they may do. */
@Composable
private fun AddDialog(
    library: Library,
    album: String,
    sharing: AlbumSharing,
    isSmart: Boolean,
    dealings: Dealings<MemberQuestion>,
    onShared: (AlbumSharing) -> Unit,
) {
    val people = viewModel(key = "people") { Asked(library.household::users) }
    var chosen by rememberSaveable { mutableStateOf<String?>(null) }
    var canAdd by rememberSaveable { mutableStateOf(false) }
    var confirms by rememberSaveable { mutableStateOf(false) }
    // Asked for whenever the dialog opens.
    LaunchedEffect(people) { people.load() }
    val taken = (sharing.members.map { it.user.id } + sharing.owner.id).toSet()
    val free = people.value?.filterNot { it.id in taken }
    val person = free?.firstOrNull { it.id == chosen }
    val share = { acceptsFuturePhotos: Boolean ->
        if (person != null) {
            dealings.send(Outcome.Done(R.string.sharing_added, person.name)) {
                onShared(library.albumMembers.put(album, person.id, canAdd, acceptsFuturePhotos))
            }
        }
    }
    ServerDialog(
        stringResource(R.string.sharing_add),
        stringResource(R.string.sharing_add_submit),
        dealings,
        canConfirm = person != null,
        onConfirm = { if (isSmart) confirms = true else share(false) },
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
                Text(stringResource(R.string.sharing_add_nobody))
            }

            else -> {
                ChoiceRows(free.map { Choice(it.id, it.name) }, chosen, enabled = !dealings.busy) { chosen = it }
                if (!isSmart) {
                    Text(stringResource(R.string.sharing_role), style = MaterialTheme.typography.titleSmall)
                    RoleChoice(canAdd, enabled = !dealings.busy) { canAdd = it }
                }
            }
        }
    }
    if (confirms && person != null) {
        FuturePhotosDialog(
            stringResource(R.string.smart_confirm_member, person.name),
            stringResource(R.string.sharing_add_submit),
            onConfirm = {
                confirms = false
                share(true)
            },
            onDismiss = { confirms = false },
        )
    }
}

@Composable
private fun RoleDialog(
    library: Library,
    album: String,
    member: AlbumMember,
    dealings: Dealings<MemberQuestion>,
    onChanged: (AlbumSharing) -> Unit,
) {
    var canAdd by rememberSaveable { mutableStateOf(member.canAdd) }
    ServerDialog(
        member.user.name,
        stringResource(R.string.sharing_change),
        dealings,
        onConfirm = { dealings.send { onChanged(library.albumMembers.put(album, member.user.id, canAdd)) } },
    ) {
        Text(stringResource(R.string.sharing_role), style = MaterialTheme.typography.titleSmall)
        RoleChoice(canAdd, enabled = !dealings.busy) { canAdd = it }
    }
}

@Composable
private fun RemoveDialog(
    library: Library,
    album: String,
    member: AlbumMember,
    labels: Labels,
    dealings: Dealings<MemberQuestion>,
    onRemoved: () -> Unit,
) {
    val name = member.user.name
    ServerDialog(
        stringResource(R.string.sharing_remove_title, name),
        stringResource(R.string.sharing_remove),
        dealings,
        onConfirm = {
            dealings.send(Outcome.Done(R.string.sharing_removed, name)) {
                library.albumMembers.remove(album, member.user.id)
                onRemoved()
            }
        },
    ) {
        Text(stringResource(R.string.sharing_remove_text, name))
        if (member.assetCount > 0) {
            Text(labels.count(R.plurals.sharing_remove_contributed, member.assetCount))
        }
    }
}

/** Whether nobody else may see the user's smart [album] for what it leaves out; false until the server said so. */
@Composable
internal fun rememberSharingBlocked(
    library: Library,
    album: String,
    isSmart: Boolean,
): Boolean {
    if (!isSmart) return false
    val model = viewModel(key = "leaves out") { Asked { library.albumMembers.leavesOut(album) } }
    LaunchedEffect(model) { model.load() }
    return model.value == true
}

/** What sharing a smart album means, or why this one is not shared. */
@Composable
internal fun SmartSharingNote(isBlocked: Boolean) {
    Surface(
        Modifier.fillMaxWidth(),
        shape = MaterialTheme.shapes.extraLarge,
        color = MaterialTheme.colorScheme.secondaryContainer,
    ) {
        Column(Modifier.padding(20.dp), Arrangement.spacedBy(4.dp)) {
            Text(
                stringResource(if (isBlocked) R.string.smart_blocked_title else R.string.smart_share_title),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                stringResource(if (isBlocked) R.string.smart_blocked_text else R.string.smart_share_text),
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}
