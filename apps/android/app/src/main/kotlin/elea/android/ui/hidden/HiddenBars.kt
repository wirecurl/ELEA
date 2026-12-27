package elea.android.ui.hidden

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.photos.FloatingBar
import elea.android.ui.photos.Labels
import elea.store.HiddenPhoto

/** The bar for the [picked] ones. */
@Composable
internal fun HiddenSelectionBar(
    picked: List<HiddenPhoto>,
    labels: Labels,
    enabled: Boolean,
    onClear: () -> Unit,
    onAction: (HiddenAction) -> Unit,
) = FloatingBar {
    IconAction(R.drawable.lucide_x, stringResource(R.string.selection_clear), onClick = onClear)
    Text(
        labels.count(R.plurals.selection_count, picked.size),
        Modifier.weight(1f).padding(horizontal = 4.dp).semantics { liveRegion = LiveRegionMode.Polite },
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.titleSmall,
    )
    HiddenActions(picked, enabled, onAction)
}

/** What can be done with [photos]; to delete them for good is behind the last button. */
@Composable
internal fun RowScope.HiddenActions(
    photos: List<HiddenPhoto>,
    enabled: Boolean,
    onAction: (HiddenAction) -> Unit,
) {
    val actions = actionsFor(photos)
    (actions - HiddenAction.DELETE).forEach {
        IconAction(it.icon, stringResource(it.label), enabled = enabled) { onAction(it) }
    }
    if (HiddenAction.DELETE !in actions) return
    var open by remember { mutableStateOf(false) }
    val isForbidden = photos.any { it.isForeign }
    Box {
        IconAction(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.more_actions)) { open = true }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            DropdownMenuItem(
                text = {
                    Column(Modifier.padding(vertical = 8.dp)) {
                        Text(stringResource(HiddenAction.DELETE.label))
                        if (isForbidden) {
                            Text(
                                stringResource(R.string.hidden_delete_forbidden),
                                Modifier.widthIn(max = 260.dp),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.bodySmall,
                            )
                        }
                    }
                },
                enabled = enabled && !isForbidden,
                leadingIcon = { EleaIcon(HiddenAction.DELETE.icon, null, size = 20.dp) },
                onClick = {
                    open = false
                    onAction(HiddenAction.DELETE)
                },
            )
        }
    }
}

/** What the user is asked before the [action] is done to [photos]. */
internal class HiddenQuestion(
    val action: HiddenAction,
    val photos: List<HiddenPhoto>,
)

@Composable
internal fun HiddenDialog(
    question: HiddenQuestion,
    labels: Labels,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    val isTrash = question.action == HiddenAction.TRASH
    val title = if (isTrash) R.plurals.trash_confirm_title else R.plurals.hidden_delete_title
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(labels.count(title, question.photos.size)) },
        text = {
            val isShared = question.photos.any { it.isShared }
            val where = if (isShared) R.string.trash_confirm_shared else R.string.trash_confirm_personal
            val texts = if (isTrash) listOf(where, R.string.hidden_trash_stays) else listOf(R.string.hidden_delete_text)
            Text(texts.map { stringResource(it) }.joinToString(" "))
        },
        confirmButton = { TextButton(onConfirm) { Text(stringResource(question.action.label)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
