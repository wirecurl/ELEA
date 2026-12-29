package elea.android.ui.albums

import androidx.annotation.DrawableRes
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SnackbarHostState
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.EditAlbumLinkRoute
import elea.android.ui.Nav
import elea.android.ui.NewAlbumLinkRoute
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.FirstStep
import elea.android.ui.components.Form
import elea.android.ui.components.IconAction
import elea.android.ui.components.Progress
import elea.android.ui.components.announced
import elea.android.ui.photos.Messages
import elea.android.ui.photos.rememberLabels
import elea.android.ui.problemText
import elea.core.ApiException
import elea.core.problem
import elea.store.AlbumLink
import kotlinx.coroutines.launch
import java.text.DateFormat
import java.time.ZonedDateTime
import java.util.Date

/**
 * The links that show an [album] to people without an account: lists and revokes them, and leads to where they are made
 * and changed.
 */
@Composable
fun AlbumLinksPage(
    albums: Albums,
    album: String,
    nav: Nav,
) {
    val library = albums.library
    val model =
        viewModel { AlbumLinksModel({ library.albumLinks(album) }, { library.revokeAlbumLink(album, it) }) }
    val all by albums.all.collectAsStateWithLifecycle()
    val shown = all?.firstOrNull { it.id == album }
    val name = shown?.name
    val isBlocked = rememberSharingBlocked(library, album, shown?.isSmart == true)
    val messages = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val resources = LocalResources.current
    var asked by rememberSaveable { mutableStateOf<String?>(null) }
    // Also after one was made or changed on the page above.
    LaunchedEffect(model) { model.refresh() }
    val make = { nav.open(NewAlbumLinkRoute(album)) }
    val canMake = model.links != null && !isBlocked

    Box(Modifier.fillMaxSize()) {
        Form(
            if (name == null) stringResource(R.string.album_share) else stringResource(R.string.links_title, name),
            nav::back,
            actions = {
                if (canMake) IconAction(R.drawable.lucide_plus, stringResource(R.string.link_new), onClick = make)
            },
        ) {
            Text(
                "${stringResource(R.string.links_text)} ${stringResource(R.string.links_edited)}",
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyLarge,
            )
            if (shown?.isSmart == true) SmartSharingNote(isBlocked)
            if (shown?.isSmart == false && shown.members > 0) {
                Text(stringResource(R.string.links_shared), style = MaterialTheme.typography.bodyLarge)
            }
            val links = model.links
            val failure = model.failure
            if (failure != null || links == null) LinksToCome(failure, model::refresh)
            if (links.orEmpty().any { it.access.adds } && rememberGuestsMayAdd(library) == false) GuestsDisabled()
            if (links?.isEmpty() == true) {
                Text(
                    stringResource(R.string.links_empty),
                    Modifier.fillMaxWidth(),
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.bodyLarge,
                )
                if (canMake) FirstStep(stringResource(R.string.link_new), make)
            } else if (links != null) {
                Column(Modifier.clip(MaterialTheme.shapes.extraLarge), Arrangement.spacedBy(2.dp)) {
                    links.forEach { link ->
                        LinkRow(
                            link,
                            enabled = model.revoking == null,
                            onEdit = { nav.open(EditAlbumLinkRoute(album, link.id)) },
                            onRevoke = { asked = link.id },
                        )
                    }
                }
            }
        }
        Messages(library, messages, Modifier.align(Alignment.BottomCenter).safeDrawingPadding())
    }
    val revoked = model.links?.firstOrNull { it.id == asked }
    if (revoked != null) {
        RevokeDialog(
            onConfirm = {
                asked = null
                model.revoke(revoked) { failure ->
                    scope.launch { messages.showSnackbar(resources.getString(revokedText(failure))) }
                }
            },
            onDismiss = { asked = null },
        )
    }
}

private fun revokedText(failure: ApiException?): Int =
    when {
        failure == null -> R.string.link_revoked
        failure.isAbout("link_not_found") -> R.string.link_gone
        else -> R.string.link_not_revoked
    }

@Composable
private fun LinkRow(
    link: AlbumLink,
    enabled: Boolean,
    onEdit: () -> Unit,
    onRevoke: () -> Unit,
) {
    val name = link.label ?: stringResource(R.string.link_unnamed, day(link.createdAt))
    val edit = stringResource(R.string.link_edit)
    val state = remember(link) { link.stateAt(ZonedDateTime.now()) }
    ListItem(
        headlineContent = { Text(name, style = MaterialTheme.typography.titleMedium) },
        modifier = Modifier.clickable(enabled, onClickLabel = edit, onClick = onEdit),
        supportingContent = {
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Text(
                    listOfNotNull(
                        stringResource(R.string.link_created, day(link.createdAt)),
                        expiry(link, state).takeIf { state != LinkState.EXPIRED },
                        stringResource(R.string.link_has_password).takeIf { link.hasPassword },
                        stringResource(if (link.originals) R.string.link_has_originals else R.string.link_has_downloads)
                            .takeIf { link.allowDownloads && link.access.shows },
                    ).joinToString(" · "),
                )
                if (link.access.adds) {
                    Mark(
                        R.drawable.lucide_image_plus,
                        stringResource(if (link.access.shows) R.string.link_adds else R.string.link_only_adds),
                        MaterialTheme.colorScheme.onSurface,
                    )
                }
                when (state) {
                    LinkState.WORKS -> {}

                    LinkState.SOON -> {
                        Mark(
                            R.drawable.lucide_clock_alert,
                            stringResource(R.string.link_expires_soon),
                            MaterialTheme.colorScheme.onSurface,
                        )
                    }

                    LinkState.EXPIRED -> {
                        Mark(R.drawable.lucide_clock_alert, expiry(link, state), MaterialTheme.colorScheme.error)
                    }
                }
            }
        },
        leadingContent = { EleaIcon(R.drawable.lucide_link, null) },
        trailingContent = {
            Box {
                var open by remember { mutableStateOf(false) }
                val actions = stringResource(R.string.link_actions, name)
                IconAction(R.drawable.lucide_ellipsis_vertical, actions, enabled = enabled) { open = true }
                DropdownMenu(open, onDismissRequest = { open = false }) {
                    MenuItem(R.drawable.lucide_pencil, R.string.link_edit) {
                        open = false
                        onEdit()
                    }
                    MenuItem(R.drawable.lucide_unlink, R.string.link_revoke) {
                        open = false
                        onRevoke()
                    }
                }
            }
        },
        colors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
    )
}

/** What the user should notice about a link. */
@Composable
private fun Mark(
    @DrawableRes icon: Int,
    text: String,
    color: Color,
) = Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
    EleaIcon(icon, null, size = 16.dp, tint = color)
    Text(text, color = color)
}

@Composable
private fun expiry(
    link: AlbumLink,
    state: LinkState,
): String {
    val expiresAt = link.expiresAt ?: return stringResource(R.string.link_never_expires)
    val text = if (state == LinkState.EXPIRED) R.string.link_expired else R.string.link_expires
    return stringResource(text, day(expiresAt))
}

/** The day of an instant where the user is. */
@Composable
private fun day(at: Long): String {
    val locale = LocalResources.current.configuration.locales[0]
    return remember(at, locale) { DateFormat.getDateInstance(DateFormat.LONG, locale).format(Date(at)) }
}

@Composable
private fun RevokeDialog(
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.link_revoke_title)) },
        text = { Text(stringResource(R.string.link_revoke_text)) },
        confirmButton = { TextButton(onConfirm) { Text(stringResource(R.string.link_revoke)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Stands for the links of an album until the server tells them, or for why it did not. */
@Composable
internal fun LinksToCome(
    failure: ApiException?,
    onRetry: () -> Unit,
) {
    if (failure == null) {
        return Box(Modifier.fillMaxWidth().padding(vertical = 24.dp), Alignment.Center) { Progress() }
    }
    LinkProblem(failure)
    OutlinedButton(onRetry, Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
        Text(stringResource(R.string.try_again))
    }
}

/** Why the server did not do what was asked about the links of an album. */
@Composable
internal fun LinkProblem(failure: ApiException) {
    Text(
        when {
            // One made on the phone reaches the server only once it can be reached.
            failure.isAbout("album_not_found") -> stringResource(R.string.links_album_unknown)

            failure.isAbout("link_not_found") -> stringResource(R.string.link_gone)

            failure.isAbout("invalid_link_expiry") -> stringResource(R.string.link_expiry_past)

            failure.isAbout("guest_uploads_disabled") -> stringResource(R.string.link_guests_disabled)

            failure.isAbout("album_not_shareable") -> stringResource(R.string.smart_blocked_text)

            else -> problemText(failure.problem())
        },
        Modifier.announced(),
        color = MaterialTheme.colorScheme.error,
        style = MaterialTheme.typography.bodyLarge,
    )
}
