package elea.android.ui.memories

import android.content.Context
import android.content.Intent
import android.provider.Settings
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.memories.LocalReminders
import elea.android.memories.MemoryNotification
import elea.android.memories.Reminders
import elea.android.ui.backup.granted
import elea.android.ui.backup.notificationPermissions
import elea.android.ui.backup.rememberOnResume
import elea.android.ui.backup.rememberPermissionRequest
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.GroupRow
import elea.android.ui.components.RowGroup
import elea.android.ui.components.SwitchRow
import elea.android.ui.components.TimeDialog
import elea.android.ui.photos.rememberLabels

/** Turns the [reminders] on once Android shows notifications; [refused] learns that the user does not allow them. */
@Composable
private fun rememberTurnOn(
    reminders: Reminders,
    refused: (mayAskAgain: Boolean) -> Unit,
): () -> Unit {
    val context = LocalContext.current
    val ask =
        rememberPermissionRequest(notificationPermissions) { mayAskAgain ->
            if (context.granted(notificationPermissions)) reminders.turn(on = true) else refused(mayAskAgain)
        }
    return { if (context.granted(notificationPermissions)) reminders.turn(on = true) else ask() }
}

/** Offers once to tell the user of days with memories. The settings have it for later. */
@Composable
internal fun ReminderOffer(modifier: Modifier = Modifier) {
    val reminders = LocalReminders.current
    val reminder by reminders.state.collectAsStateWithLifecycle()
    val turnOn = rememberTurnOn(reminders) { reminders.decline() }
    if (reminder.isAnswered) return
    RowGroup(modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))) {
        Column(
            Modifier
                .fillMaxWidth()
                .background(MaterialTheme.colorScheme.surfaceContainer)
                .padding(start = 16.dp, top = 12.dp, end = 8.dp),
        ) {
            Row(
                Modifier.padding(end = 8.dp),
                horizontalArrangement = Arrangement.spacedBy(12.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                EleaIcon(R.drawable.lucide_bell, null, size = 20.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Text(stringResource(R.string.reminder_offer), style = MaterialTheme.typography.bodyMedium)
            }
            FlowRow(Modifier.fillMaxWidth(), Arrangement.End) {
                TextButton(reminders::decline) { Text(stringResource(R.string.reminder_decline)) }
                TextButton(turnOn) { Text(stringResource(R.string.reminder_accept)) }
            }
        }
    }
}

/** What the settings have of the [reminders]. */
@Composable
internal fun ReminderRows(reminders: Reminders) {
    val context = LocalContext.current
    val labels = rememberLabels()
    val reminder by reminders.state.collectAsStateWithLifecycle()
    val isAllowed = rememberOnResume(MemoryNotification::isAllowed)
    val turnOn = rememberTurnOn(reminders) { mayAskAgain -> if (!mayAskAgain) context.openNotificationSettings() }
    var choosing by rememberSaveable { mutableStateOf(false) }
    val time = stringResource(R.string.reminder_time)
    RowGroup(label = stringResource(R.string.memories)) {
        SwitchRow(
            stringResource(R.string.reminder_title),
            reminder.isOn,
            summary = stringResource(R.string.reminder_summary),
        ) { on -> if (on) turnOn() else reminders.turn(on = false) }
        if (reminder.isOn && !isAllowed) {
            GroupRow(
                stringResource(R.string.reminder_blocked),
                icon = R.drawable.lucide_circle_exclamation_point,
                summary = stringResource(R.string.reminder_blocked_summary),
                color = MaterialTheme.colorScheme.error,
                onClick = context::openNotificationSettings,
            )
        }
        if (reminder.isOn) {
            val shown = stringResource(R.string.reminder_time_summary, labels.time(reminder.time))
            GroupRow(time, icon = R.drawable.lucide_clock, summary = shown) { choosing = true }
        }
    }
    if (choosing) TimeDialog(time, reminder.time, labels.is24Hours, reminders::choose) { choosing = false }
}

private fun Context.openNotificationSettings() =
    startActivity(
        Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName),
    )
