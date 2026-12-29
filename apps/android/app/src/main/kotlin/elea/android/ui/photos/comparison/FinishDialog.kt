package elea.android.ui.photos.comparison

import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.photos.Labels

/**
 * Asks what becomes of the photos [taken] out of a comparison, by where they are: those of the library stay or go to the
 * trash, all others stay where they are.
 */
@Composable
internal fun FinishDialog(
    taken: List<ComparedPhoto.Origin>,
    isShared: Boolean,
    labels: Labels,
    onTrash: () -> Unit,
    onLeave: () -> Unit,
    onDismiss: () -> Unit,
) {
    val (own, onPhone, inAlbum) = ComparedPhoto.Origin.entries.map { origin -> taken.count { it == origin } }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(labels.count(R.plurals.comparison_finish_title, own)) },
        text = {
            Text(
                listOfNotNull(
                    labels.count(R.plurals.comparison_finish_text, own),
                    stringResource(if (isShared) R.string.trash_confirm_shared else R.string.trash_confirm_personal),
                    labels.count(R.plurals.comparison_finish_phone, onPhone).takeIf { onPhone > 0 },
                    labels.count(R.plurals.comparison_finish_album, inAlbum).takeIf { inAlbum > 0 },
                ).joinToString(" "),
            )
        },
        confirmButton = { TextButton(onTrash) { Text(labels.count(R.plurals.comparison_finish_trash, own)) } },
        dismissButton = {
            TextButton(onDismiss) { Text(stringResource(R.string.cancel)) }
            TextButton(onLeave) { Text(stringResource(R.string.comparison_finish_leave)) }
        },
    )
}
