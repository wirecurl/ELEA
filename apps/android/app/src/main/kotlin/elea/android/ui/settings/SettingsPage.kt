package elea.android.ui.settings

import android.os.Build
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.EleaApp
import elea.android.R
import elea.android.ThemeChoice
import elea.android.session.rememberLocalNetworkAccess
import elea.android.ui.BackupRoute
import elea.android.ui.LicencesRoute
import elea.android.ui.Nav
import elea.android.ui.Route
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceDialog
import elea.android.ui.components.GroupRow
import elea.android.ui.components.Initials
import elea.android.ui.components.Page
import elea.android.ui.components.RowGroup
import elea.android.ui.components.pageScroll
import elea.android.ui.lock.LockRows
import elea.android.ui.memories.ReminderRows
import elea.android.ui.photos.PhonePhotosRow
import elea.android.ui.problemText
import elea.core.ApiClient
import elea.core.ApiException
import elea.core.Problem
import elea.core.ServerInfo
import elea.core.SessionState
import kotlinx.coroutines.launch

/** The pages below the settings, in the order they are listed. */
private enum class SettingsEntry(
    val route: Route,
    @StringRes val label: Int,
    @DrawableRes val icon: Int,
) {
    Backup(BackupRoute, R.string.backup_title, R.drawable.lucide_cloud_upload),
    Licences(LicencesRoute, R.string.licences, R.drawable.lucide_scale),
}

@Composable
fun SettingsPage(
    app: EleaApp,
    account: SessionState.SignedIn,
    nav: Nav,
) {
    val list = rememberLazyListState()
    var signingOut by rememberSaveable { mutableStateOf(false) }
    Page(stringResource(R.string.settings), list.pageScroll(), onBack = nav::back) { covered ->
        LazyColumn(Modifier.fillMaxSize(), list, covered) {
            item { AccountRows(account) }
            item {
                RowGroup(label = stringResource(R.string.app_name)) {
                    ThemeRow(app)
                    if (Build.VERSION.SDK_INT >= 33) LanguageRow()
                    SettingsEntry.entries.forEach {
                        GroupRow(stringResource(it.label), icon = it.icon) { nav.open(it.route) }
                    }
                    VersionRow(account.api)
                }
            }
            item { ReminderRows(app.reminders) }
            item { LockRows(app.lock) }
            item {
                RowGroup(label = stringResource(R.string.this_device)) {
                    GroupRow(
                        account.device.name,
                        icon = R.drawable.lucide_smartphone,
                        summary = stringResource(R.string.this_device_summary),
                    )
                    PhonePhotosRow()
                    GroupRow(
                        stringResource(R.string.sign_out),
                        icon = R.drawable.lucide_log_out,
                        color = MaterialTheme.colorScheme.error,
                        leadsOn = false,
                    ) { signingOut = true }
                }
            }
        }
    }
    if (signingOut) SignOutDialog(app, account) { signingOut = false }
}

@Composable
private fun AccountRows(account: SessionState.SignedIn) {
    RowGroup(label = stringResource(R.string.account)) {
        GroupRow(account.me.name, summary = account.me.username, leading = { Initials(account.me.name) })
        GroupRow(
            stringResource(R.string.server),
            icon = R.drawable.lucide_server,
            summary =
                account.api.server
                    .toString()
                    .removeSuffix("/"),
        )
    }
}

@Composable
private fun ThemeRow(app: EleaApp) {
    val theme by app.appearance.theme.collectAsStateWithLifecycle()
    var choosing by rememberSaveable { mutableStateOf(false) }
    val choices =
        listOf(
            Choice(ThemeChoice.System, stringResource(R.string.theme_system)),
            Choice(ThemeChoice.Light, stringResource(R.string.theme_light)),
            Choice(ThemeChoice.Dark, stringResource(R.string.theme_dark)),
        )
    val title = stringResource(R.string.theme)
    val current = choices.firstOrNull { it.value == theme }?.label
    GroupRow(title, icon = R.drawable.lucide_sun_moon, summary = current) { choosing = true }
    if (choosing) ChoiceDialog(title, choices, theme, app.appearance::choose) { choosing = false }
}

@Composable
private fun VersionRow(api: ApiClient) {
    // Only the server knows its version, so without it there is only the app's.
    val server by produceState<String?>(null, api) {
        value =
            try {
                api.get<ServerInfo>("api/server").version
            } catch (_: ApiException) {
                null
            }
    }
    val context = LocalContext.current
    val app =
        remember(context) {
            context.packageManager
                .getPackageInfo(context.packageName, 0)
                .versionName
                .orEmpty()
        }
    GroupRow(
        stringResource(R.string.version),
        icon = R.drawable.lucide_info,
        summary = server?.let { stringResource(R.string.version_with_server, app, it) } ?: app,
    )
}

/** Signing out needs the server, so the dialog stays until it answered and says why when it did not work. */
@Composable
private fun SignOutDialog(
    app: EleaApp,
    account: SessionState.SignedIn,
    onDismiss: () -> Unit,
) {
    val scope = rememberCoroutineScope()
    val localNetwork = rememberLocalNetworkAccess()
    var busy by remember { mutableStateOf(false) }
    var problem by remember { mutableStateOf<Problem?>(null) }
    val library by app.libraries.current.collectAsStateWithLifecycle()
    // Goes down while the dialog is open: the app keeps sending.
    val unsent = library?.run { status.collectAsStateWithLifecycle().value.waiting } ?: 0
    AlertDialog(
        onDismissRequest = { if (!busy) onDismiss() },
        confirmButton = {
            TextButton(
                {
                    busy = true
                    scope.launch {
                        val reachable = localNetwork.ensure(account.api.server)
                        problem = if (reachable) app.session.signOut() else Problem.LocalNetworkDenied
                        busy = false
                    }
                },
                enabled = !busy,
            ) { Text(stringResource(R.string.sign_out)) }
        },
        dismissButton = { TextButton(onDismiss, enabled = !busy) { Text(stringResource(R.string.cancel)) } },
        title = { Text(stringResource(R.string.sign_out_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                Text(stringResource(R.string.sign_out_text, account.api.server.host))
                if (unsent > 0) {
                    Text(
                        pluralStringResource(R.plurals.sign_out_unsent, unsent, unsent),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
                problem?.let {
                    Text(
                        stringResource(R.string.sign_out_failed) + " " + problemText(it),
                        Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        },
    )
}
