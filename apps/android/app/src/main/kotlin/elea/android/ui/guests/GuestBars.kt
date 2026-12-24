package elea.android.ui.guests

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.photos.FloatingBar
import elea.android.ui.photos.Labels
import elea.store.GuestFile
import elea.store.GuestFilter

/** The bar for the [picked] files, with what keeps some of them from being accepted above it. */
@Composable
internal fun GuestSelectionBar(
    picked: List<GuestFile>,
    filter: GuestFilter,
    online: Boolean,
    enabled: Boolean,
    labels: Labels,
    onClear: () -> Unit,
    onDecide: (GuestDecision) -> Unit,
    modifier: Modifier = Modifier,
) {
    val acceptance = remember(picked) { Acceptance(picked) }
    Column(modifier, Arrangement.spacedBy(8.dp), Alignment.CenterHorizontally) {
        when {
            !online -> BarNote(stringResource(R.string.household_offline))
            filter == GuestFilter.WAITING -> acceptance.obstacle(LocalResources.current, labels)?.let { BarNote(it) }
        }
        FloatingBar {
            IconAction(R.drawable.lucide_x, stringResource(R.string.selection_clear), onClick = onClear)
            Text(
                labels.count(R.plurals.selection_count, picked.size),
                Modifier
                    .weight(1f)
                    .padding(horizontal = 4.dp)
                    .semantics { liveRegion = LiveRegionMode.Polite },
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                style = MaterialTheme.typography.titleSmall,
            )
            Decisions(filter, enabled, canAccept = acceptance.ready.isNotEmpty(), onDecide)
        }
    }
}

/** What can be decided about files of the list for [filter]. */
@Composable
internal fun RowScope.Decisions(
    filter: GuestFilter,
    enabled: Boolean,
    canAccept: Boolean,
    onDecide: (GuestDecision) -> Unit,
) {
    @Composable
    fun Button(
        decision: GuestDecision,
        isPossible: Boolean = true,
    ) = IconAction(decision.icon, stringResource(decision.label), enabled = enabled && isPossible) {
        onDecide(decision)
    }

    when (filter) {
        GuestFilter.WAITING -> {
            Button(GuestDecision.ACCEPT, canAccept)
            Button(GuestDecision.REFUSE)
        }

        GuestFilter.REFUSED -> {
            Button(GuestDecision.RESTORE)
            MoreDecisions(enabled) { onDecide(GuestDecision.DELETE) }
        }
    }
}

@Composable
private fun MoreDecisions(
    enabled: Boolean,
    onDelete: () -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconAction(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.more_actions), enabled = enabled) {
            open = true
        }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            DropdownMenuItem(
                text = { Text(stringResource(GuestDecision.DELETE.label)) },
                leadingIcon = { EleaIcon(GuestDecision.DELETE.icon, null, size = 20.dp) },
                onClick = {
                    open = false
                    onDelete()
                },
            )
        }
    }
}

/** A sentence above a bar. */
@Composable
internal fun BarNote(text: String) =
    Surface(
        shape = MaterialTheme.shapes.large,
        color = MaterialTheme.colorScheme.surfaceContainer.copy(alpha = 0.94f),
    ) {
        Text(
            text,
            Modifier.padding(horizontal = 16.dp, vertical = 10.dp),
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
