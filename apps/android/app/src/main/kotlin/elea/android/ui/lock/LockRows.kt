package elea.android.ui.lock

import android.app.admin.DevicePolicyManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.lock.AppLock
import elea.android.lock.LockDelay
import elea.android.lock.lockForbidsScreenshots
import elea.android.ui.backup.rememberOnResume
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceDialog
import elea.android.ui.components.GroupRow
import elea.android.ui.components.RowGroup
import elea.android.ui.components.SwitchRow

/** What the settings have of the [lock]. */
@Composable
internal fun LockRows(lock: AppLock) {
    val context = LocalContext.current
    val choice by lock.choice.collectAsStateWithLifecycle()
    val canHold = rememberOnResume { lock.holds }
    val title = stringResource(R.string.lock_switch)
    RowGroup(label = stringResource(R.string.lock)) {
        if (canHold || choice.isOn) {
            SwitchRow(title, choice.isOn, summary = stringResource(R.string.lock_switch_summary), onChange = lock::turn)
        } else {
            GroupRow(
                title,
                icon = R.drawable.lucide_lock,
                summary = stringResource(R.string.lock_needs_screen_lock),
                onClick = context::openScreenLockSettings,
            )
        }
        lock.problem?.let {
            GroupRow(it, icon = R.drawable.lucide_circle_exclamation_point, color = MaterialTheme.colorScheme.error)
        }
        if (choice.isOn) {
            if (!canHold) {
                GroupRow(
                    stringResource(R.string.lock_loose_title),
                    icon = R.drawable.lucide_circle_exclamation_point,
                    summary = stringResource(R.string.lock_loose_text),
                    color = MaterialTheme.colorScheme.error,
                    onClick = context::openScreenLockSettings,
                )
            }
            DelayRow(choice.delay, lock::choose)
            val note = if (lockForbidsScreenshots) R.string.lock_note_screenshots else R.string.lock_note
            GroupRow(stringResource(note), icon = R.drawable.lucide_info)
        }
    }
}

@Composable
private fun DelayRow(
    delay: LockDelay,
    onChoose: (LockDelay) -> Unit,
) {
    var chooses by rememberSaveable { mutableStateOf(false) }
    val title = stringResource(R.string.lock_delay)
    GroupRow(title, icon = R.drawable.lucide_timer, summary = delay.label()) { chooses = true }
    if (chooses) {
        val choices = LockDelay.entries.map { Choice(it, it.label()) }
        ChoiceDialog(title, choices, delay, onChoose) { chooses = false }
    }
}

@Composable
private fun LockDelay.label(): String {
    val minutes = time.inWholeMinutes.toInt()
    if (minutes == 0) return stringResource(R.string.lock_at_once)
    return pluralStringResource(R.plurals.lock_after_minutes, minutes, minutes)
}

/** Leads to where Android has a PIN and the like set up. */
internal fun Context.openScreenLockSettings() =
    try {
        startActivity(Intent(DevicePolicyManager.ACTION_SET_NEW_PASSWORD))
    } catch (_: ActivityNotFoundException) {
        startActivity(Intent(Settings.ACTION_SECURITY_SETTINGS))
    }
