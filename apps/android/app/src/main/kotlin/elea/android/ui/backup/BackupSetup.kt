package elea.android.ui.backup

import android.content.Context
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Page
import elea.android.ui.components.Readable
import elea.android.ui.components.pageScroll
import elea.backup.Backup
import elea.backup.BackupSettings
import elea.core.SessionState

private enum class Step { MEDIA, LOCATION, FOLDERS, NOTIFICATIONS, BATTERY }

/** What Android has granted already needs no step of its own. */
private fun Context.isSettled(
    step: Step,
    settings: BackupSettings,
): Boolean =
    when (step) {
        // One is enough: a selection of photos is a choice too.
        Step.MEDIA -> mediaPermissions.any { it !in locationPermissions && granted(listOf(it)) }

        Step.LOCATION -> granted(locationPermissions) || settings.withoutLocations

        Step.FOLDERS -> false

        Step.NOTIFICATIONS -> granted(notificationPermissions)

        Step.BATTERY -> runsInBackground()
    }

/**
 * Leads through what the backup needs, one question at a time. The backup turns on once the folders are chosen; the
 * questions after that only make it better, so leaving there is fine.
 */
@Composable
fun BackupSetup(
    backup: Backup,
    account: SessionState.SignedIn,
    nav: Nav,
) {
    val settings by backup.settings.collectAsStateWithLifecycle()
    var step by rememberSaveable { mutableStateOf(Step.MEDIA) }
    val settled = rememberOnResume { context -> Step.entries.filter { context.isSettled(it, settings) } }
    val next = { Step.entries.getOrNull(step.ordinal + 1)?.let { step = it } ?: nav.back() }
    // Also when the answer was given in the settings of the phone.
    LaunchedEffect(step, settled) { if (step in settled) next() }
    if (step in settled) return
    val context = LocalContext.current
    when (step) {
        Step.MEDIA -> {
            PermissionStep(
                mediaPermissions,
                R.string.backup_media_title,
                R.drawable.lucide_images,
                R.string.backup_media_text,
                blockedText = R.string.backup_media_denied,
                onDismiss = nav::back,
                onBack = nav::back,
            )
        }

        Step.LOCATION -> {
            PermissionStep(
                locationPermissions,
                R.string.backup_location_title,
                R.drawable.lucide_map_pin,
                R.string.backup_location_text,
                dismiss = R.string.backup_location_without,
                onDismiss = {
                    backup.change { it.copy(withoutLocations = true) }
                    next()
                },
                onBack = nav::back,
            )
        }

        Step.FOLDERS -> {
            val target = stringResource(R.string.backup_target, account.api.server.host, account.me.username)
            FolderPage(backup, settings, nav::back, target) {
                backup.change { it.copy(on = true) }
                next()
            }
        }

        Step.NOTIFICATIONS -> {
            PermissionStep(
                notificationPermissions,
                R.string.backup_notifications_title,
                R.drawable.lucide_bell,
                R.string.backup_notifications_text,
                onDismiss = next,
                onRefused = next,
                onBack = nav::back,
            )
        }

        Step.BATTERY -> {
            StepPage(
                stringResource(R.string.backup_battery_title),
                R.drawable.lucide_battery_charging,
                stringResource(R.string.backup_battery_text),
                confirm = stringResource(R.string.backup_allow),
                onConfirm = context::askToRunInBackground,
                onBack = nav::back,
                dismiss = stringResource(R.string.backup_not_now),
                onDismiss = next,
            )
        }
    }
}

/** Asks for [permissions], and once Android no longer shows its dialog, for a visit to the settings. */
@Composable
private fun PermissionStep(
    permissions: List<String>,
    @StringRes title: Int,
    @DrawableRes icon: Int,
    @StringRes text: Int,
    onDismiss: () -> Unit,
    onBack: () -> Unit,
    @StringRes dismiss: Int = R.string.backup_not_now,
    @StringRes blockedText: Int = text,
    onRefused: () -> Unit = {},
) {
    val context = LocalContext.current
    // Each step has a state of its own, though they take the same place.
    key(title) {
        var blocked by rememberSaveable { mutableStateOf(false) }
        val request =
            rememberPermissionRequest(permissions) { mayAskAgain ->
                if (!context.granted(permissions)) {
                    blocked = !mayAskAgain
                    onRefused()
                }
            }
        StepPage(
            stringResource(title),
            icon,
            stringResource(if (blocked) blockedText else text),
            confirm = stringResource(if (blocked) R.string.backup_open_settings else R.string.backup_allow),
            onConfirm = { if (blocked) context.openAppSettings() else request() },
            onBack = onBack,
            dismiss = stringResource(dismiss),
            onDismiss = onDismiss,
        )
    }
}

/** One question or statement on a page of its own. */
@Composable
internal fun StepPage(
    title: String,
    @DrawableRes icon: Int,
    text: String,
    confirm: String,
    onConfirm: () -> Unit,
    onBack: () -> Unit,
    dismiss: String? = null,
    onDismiss: () -> Unit = {},
    more: @Composable () -> Unit = {},
) {
    val scroll = rememberScrollState()
    Page(title, scroll.pageScroll(), onBack = onBack) { covered ->
        Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(covered)) {
            Readable {
                Column(
                    Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 4.dp),
                    Arrangement.spacedBy(16.dp),
                ) {
                    EleaIcon(icon, null, size = 40.dp, tint = MaterialTheme.colorScheme.primary)
                    Text(
                        text,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyLarge,
                    )
                    Button(onConfirm, Modifier.fillMaxWidth().heightIn(min = 52.dp)) { Text(confirm) }
                    dismiss?.let {
                        OutlinedButton(onDismiss, Modifier.fillMaxWidth().heightIn(min = 52.dp)) { Text(it) }
                    }
                }
            }
            more()
        }
    }
}
