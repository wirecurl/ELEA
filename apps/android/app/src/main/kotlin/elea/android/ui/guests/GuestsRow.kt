package elea.android.ui.guests

import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.components.GroupRow
import elea.android.ui.photos.rememberLabels
import elea.store.GuestSummary

/** Leads to what guests sent and says how much of it waits. */
@Composable
internal fun GuestsRow(
    summary: GuestSummary,
    onOpen: () -> Unit,
) {
    val labels = rememberLabels()
    GroupRow(
        stringResource(R.string.guests),
        icon = R.drawable.lucide_inbox,
        summary = summary.waiting.takeIf { it > 0 }?.let { labels.count(R.plurals.guests_waiting_count, it) },
        onClick = onOpen,
    )
}
