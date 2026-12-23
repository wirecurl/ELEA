package elea.android.ui.backup

import android.content.Context
import android.text.format.Formatter
import androidx.annotation.DrawableRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.session.rememberLocalNetworkAccess
import elea.android.ui.BackupFailedRoute
import elea.android.ui.BackupFoldersRoute
import elea.android.ui.BackupSetupRoute
import elea.android.ui.FreeSpaceRoute
import elea.android.ui.Nav
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.GroupRow
import elea.android.ui.components.Page
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.SwitchRow
import elea.android.ui.components.pageScroll
import elea.android.ui.space.SpaceCard
import elea.backup.Backup
import elea.backup.BackupSettings
import elea.backup.BackupStatus
import elea.backup.Waiting
import elea.core.SessionState
import elea.store.Library
import kotlinx.coroutines.launch

/** How the backup of this phone is doing and what it may do, or the way to set it up. */
@Composable
fun BackupPage(
    backup: Backup,
    library: Library,
    account: SessionState.SignedIn,
    nav: Nav,
) {
    val settings by backup.settings.collectAsStateWithLifecycle()
    if (settings.on) {
        Overview(backup, library, settings, account, nav)
    } else {
        StepPage(
            stringResource(R.string.backup_title),
            R.drawable.lucide_cloud_upload,
            stringResource(R.string.backup_intro_text),
            confirm = stringResource(R.string.backup_set_up),
            onConfirm = { nav.open(BackupSetupRoute) },
            onBack = nav::back,
        ) { SharedWithoutBackup(backup, settings, account, nav) }
    }
}

/** What other apps shared is uploaded without a backup too. Here is how that is doing while there is something to say. */
@Composable
private fun SharedWithoutBackup(
    backup: Backup,
    settings: BackupSettings,
    account: SessionState.SignedIn,
    nav: Nav,
) {
    val status = backup.status.collectAsStateWithLifecycle(initialValue = null).value ?: return
    if (status.sharedLeft + status.failed == 0) return
    val context = LocalContext.current
    val isLeft = status.sharedLeft > 0
    Readable {
        Column(
            Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 16.dp),
            Arrangement.spacedBy(12.dp),
        ) {
            Text(
                stringResource(R.string.receive_backup_title),
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.titleLarge,
            )
            if (isLeft) {
                Text(
                    stringResource(
                        R.string.backup_status_left,
                        counted(status.photosLeft, status.videosLeft),
                        Formatter.formatShortFileSize(context, status.bytesLeft),
                    ),
                    style = MaterialTheme.typography.bodyLarge,
                )
                status.waiting?.let { Quiet(stringResource(it.label)) }
                if (status.waiting == Waiting.SERVER || status.waiting == Waiting.TURN) {
                    FilledTonalButton(backup::tryNow) { Text(stringResource(R.string.backup_try_now)) }
                }
            }
            if (status.failed > 0) {
                OutlinedButton({ nav.open(BackupFailedRoute) }, Modifier.fillMaxWidth().heightIn(min = 52.dp)) {
                    Text(pluralStringResource(R.plurals.backup_failed_count, status.failed, status.failed))
                }
            }
        }
    }
    if (isLeft) {
        if (status.waiting == Waiting.LOCAL_NETWORK) LocalNetworkCard(backup, account)
        ConditionRows(backup, settings)
    }
}

@Composable
private fun Overview(
    backup: Backup,
    library: Library,
    settings: BackupSettings,
    account: SessionState.SignedIn,
    nav: Nav,
) {
    val status by backup.status.collectAsStateWithLifecycle(initialValue = null)
    val runsInBackground = rememberOnResume(Context::runsInBackground)
    val context = LocalContext.current
    val list = rememberLazyListState()
    Page(stringResource(R.string.backup_title), list.pageScroll(), onBack = nav::back) { covered ->
        // Reading the record takes a moment; until then there is nothing true to show.
        val shown = status ?: return@Page
        LazyColumn(Modifier.fillMaxSize(), list, covered, verticalArrangement = Arrangement.spacedBy(12.dp)) {
            item { StatusCard(shown, settings, onTry = backup::tryNow) { nav.open(BackupFoldersRoute) } }
            if (shown.waiting == Waiting.LOCAL_NETWORK) item { LocalNetworkCard(backup, account) }
            if (!shown.access.all || !shown.access.locations) item { MediaCard(shown, settings, backup) }
            if (!runsInBackground) {
                item {
                    AttentionCard(
                        R.drawable.lucide_battery_charging,
                        stringResource(R.string.backup_battery_title),
                        stringResource(R.string.backup_battery_text),
                    ) { AllowButton(onClick = context::askToRunInBackground) }
                }
            }
            if (shown.failed > 0) {
                item {
                    RowGroup {
                        GroupRow(
                            pluralStringResource(R.plurals.backup_failed_count, shown.failed, shown.failed),
                            icon = R.drawable.lucide_circle_exclamation_point,
                            color =
                                if (shown.failed > shown.deleted) {
                                    MaterialTheme.colorScheme.error
                                } else {
                                    LocalContentColor.current
                                },
                        ) { nav.open(BackupFailedRoute) }
                    }
                }
            }
            item { SpaceCard(library) { nav.open(FreeSpaceRoute) } }
            item {
                RowGroup {
                    SwitchRow(stringResource(R.string.backup_switch), settings.on) { on ->
                        backup.change { it.copy(on = on) }
                    }
                    GroupRow(stringResource(R.string.backup_folders), summary = folderNames(settings.folders)) {
                        nav.open(BackupFoldersRoute)
                    }
                }
            }
            item { ConditionRows(backup, settings) }
        }
    }
}

@Composable
private fun ConditionRows(
    backup: Backup,
    settings: BackupSettings,
) {
    RowGroup(label = stringResource(R.string.backup_conditions)) {
        SwitchRow(stringResource(R.string.backup_conditions_photos), settings.photosOverMobile) { on ->
            backup.change { it.copy(photosOverMobile = on) }
        }
        SwitchRow(stringResource(R.string.backup_conditions_videos), settings.videosOverMobile) { on ->
            backup.change { it.copy(videosOverMobile = on) }
        }
        SwitchRow(stringResource(R.string.backup_conditions_charging), settings.onlyWhileCharging) { on ->
            backup.change { it.copy(onlyWhileCharging = on) }
        }
    }
    Readable {
        Text(
            stringResource(R.string.backup_conditions_hint),
            Modifier.fillMaxWidth().padding(horizontal = 28.dp, vertical = 10.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

@Composable
private fun StatusCard(
    status: BackupStatus,
    settings: BackupSettings,
    onTry: () -> Unit,
    onFolders: () -> Unit,
) {
    val context = LocalContext.current
    val waiting = status.waiting
    Card(statusIcon(status, settings), stringResource(headline(status, settings))) {
        explanation(status)?.let { Text(it, style = MaterialTheme.typography.bodyLarge) }
        if (waiting == null && settings.folders.isEmpty()) {
            Text(stringResource(R.string.backup_folders_none_text), style = MaterialTheme.typography.bodyLarge)
            FilledTonalButton(onFolders) { Text(stringResource(R.string.backup_folders)) }
        }
        status.transfer?.takeIf { status.running }?.let { transfer ->
            LinearProgressIndicator(
                progress = { if (transfer.size == 0L) 0f else transfer.sent.toFloat() / transfer.size },
                modifier = Modifier.fillMaxWidth().padding(vertical = 4.dp),
            )
            Quiet(transfer.name)
        }
        if (status.photosLeft + status.videosLeft > 0) {
            Text(
                stringResource(
                    R.string.backup_status_left,
                    counted(status.photosLeft, status.videosLeft),
                    Formatter.formatShortFileSize(context, status.bytesLeft),
                ),
                style = MaterialTheme.typography.bodyLarge,
            )
        }
        if (status.photosBackedUp + status.videosBackedUp > 0) {
            Quiet(
                stringResource(
                    R.string.backup_status_backed_up,
                    counted(status.photosBackedUp, status.videosBackedUp),
                ),
            )
        }
        Quiet(
            status.lastSuccessMillis?.let { stringResource(R.string.backup_status_last, moment(context, it)) }
                ?: stringResource(R.string.backup_status_never),
        )
        if (waiting == Waiting.SERVER || waiting == Waiting.TURN) {
            FilledTonalButton(onTry) { Text(stringResource(R.string.backup_try_now)) }
        }
    }
}

@DrawableRes
private fun statusIcon(
    status: BackupStatus,
    settings: BackupSettings,
): Int =
    when (status.waiting) {
        Waiting.SIGNED_OUT, Waiting.MEDIA_ACCESS, Waiting.LOCATION_ACCESS, Waiting.LOCAL_NETWORK -> {
            R.drawable.lucide_circle_exclamation_point
        }

        null -> {
            when {
                status.running -> R.drawable.lucide_cloud_upload
                settings.folders.isEmpty() || status.failed > 0 -> R.drawable.lucide_circle_exclamation_point
                else -> R.drawable.lucide_circle_check
            }
        }

        else -> {
            R.drawable.lucide_clock
        }
    }

@Composable
private fun Quiet(text: String) =
    Text(
        text,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyMedium,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
    )

/** Android asks once or twice; after that only its settings help, and the status says which one. */
@Composable
private fun LocalNetworkCard(
    backup: Backup,
    account: SessionState.SignedIn,
) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val localNetwork = rememberLocalNetworkAccess()
    AttentionCard(R.drawable.lucide_network, stringResource(R.string.server), account.api.server.host) {
        AllowButton {
            scope.launch { if (localNetwork.ensure(account.api.server)) backup.opened() else context.openAppSettings() }
        }
    }
}

/** What of the user's media the backup cannot see, with the way to change that. */
@Composable
private fun MediaCard(
    status: BackupStatus,
    settings: BackupSettings,
    backup: Backup,
) {
    val context = LocalContext.current
    var blocked by rememberSaveable { mutableStateOf(false) }
    val request =
        rememberPermissionRequest(mediaPermissions) { mayAskAgain ->
            blocked = !mayAskAgain
            backup.opened()
        }
    val allow =
        @Composable { text: Int ->
            if (blocked) {
                AllowButton(R.string.backup_open_settings, context::openAppSettings)
            } else {
                AllowButton(text, request)
            }
        }
    when {
        !status.access.any -> {
            AttentionCard(
                R.drawable.lucide_images,
                stringResource(R.string.backup_media_title),
                stringResource(if (blocked) R.string.backup_media_denied else R.string.backup_media_text),
            ) { allow(R.string.backup_allow) }
        }

        !status.access.locations && !settings.withoutLocations -> {
            AttentionCard(
                R.drawable.lucide_map_pin,
                stringResource(R.string.backup_location_title),
                stringResource(R.string.backup_location_text),
            ) {
                TextButton({ backup.change { it.copy(withoutLocations = true) } }) {
                    Text(stringResource(R.string.backup_location_without))
                }
                allow(R.string.backup_allow)
            }
        }

        !status.access.locations -> {
            AttentionCard(
                R.drawable.lucide_map_pin,
                stringResource(R.string.backup_places_missing_title),
                stringResource(R.string.backup_places_missing_text),
            ) { allow(R.string.backup_allow) }
        }

        else -> {
            AttentionCard(
                R.drawable.lucide_images,
                stringResource(R.string.backup_partial_title),
                stringResource(R.string.backup_partial_text),
            ) { allow(R.string.backup_partial_allow) }
        }
    }
}

@Composable
internal fun AllowButton(
    text: Int = R.string.backup_allow,
    onClick: () -> Unit,
) = FilledTonalButton(onClick) { Text(stringResource(text)) }

@Composable
internal fun AttentionCard(
    @DrawableRes icon: Int,
    title: String,
    text: String,
    actions: @Composable () -> Unit,
) = Card(icon, title) {
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
    FlowRow(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp, Alignment.End)) { actions() }
}

@Composable
private fun Card(
    @DrawableRes icon: Int,
    title: String,
    content: @Composable ColumnScope.() -> Unit,
) {
    RowGroup {
        Column(
            Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surfaceContainer).padding(20.dp),
            Arrangement.spacedBy(8.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(12.dp), verticalAlignment = Alignment.CenterVertically) {
                EleaIcon(icon, null, tint = MaterialTheme.colorScheme.primary)
                Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
            }
            content()
        }
    }
}
