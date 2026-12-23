package elea.android.ui.backup

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.GroupRow
import elea.android.ui.components.Page
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.pageScroll
import elea.backup.Backup
import elea.backup.FailedFile

/** The files the server refused, each with the reason and a way to send it again. */
@Composable
fun BackupFailedPage(
    backup: Backup,
    nav: Nav,
) {
    val found by backup.failed.collectAsStateWithLifecycle(initialValue = null)
    var discarded by remember { mutableStateOf<FailedFile?>(null) }
    discarded?.let { file ->
        DiscardDialog(file.name, onConfirm = { backup.discard(file.key) }, onDismiss = { discarded = null })
    }
    val list = rememberLazyListState()
    Page(stringResource(R.string.backup_failed), list.pageScroll(), onBack = nav::back) { covered ->
        val failed = found ?: return@Page
        LazyColumn(Modifier.fillMaxSize(), list, covered, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            item {
                Readable {
                    Column(
                        Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 8.dp),
                        Arrangement.spacedBy(12.dp),
                    ) {
                        Text(
                            stringResource(
                                if (failed.isEmpty()) R.string.backup_failed_none else R.string.backup_failed_text,
                            ),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodyLarge,
                        )
                        if (failed.size > 1) {
                            FilledTonalButton({ backup.retry() }) {
                                Text(stringResource(R.string.backup_failed_retry_all))
                            }
                        }
                    }
                }
            }
            items(failed, key = { "${it.key.volume}/${it.key.id}" }) {
                FailedRow(it, onRetry = { backup.retry(it.key) }, onDiscard = { discarded = it })
            }
        }
    }
}

@Composable
private fun FailedRow(
    file: FailedFile,
    onRetry: () -> Unit,
    onDiscard: () -> Unit,
) {
    val retryThis = stringResource(R.string.backup_failed_retry_file, file.name)
    val discardThis = stringResource(R.string.receive_discard_file, file.name)
    RowGroup {
        GroupRow(
            file.name,
            summary = reason(file.reason),
            trailing = {
                Column(horizontalAlignment = Alignment.End) {
                    TextButton(onRetry, Modifier.semantics { contentDescription = retryThis }) {
                        Text(stringResource(R.string.backup_failed_retry))
                    }
                    // Any other file is the user's own, and in the folders that are backed up.
                    if (file.isShared) {
                        TextButton(onDiscard, Modifier.semantics { contentDescription = discardThis }) {
                            Text(stringResource(R.string.receive_discard))
                        }
                    }
                }
            },
        )
    }
}

@Composable
private fun DiscardDialog(
    name: String,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) = AlertDialog(
    onDismissRequest = onDismiss,
    title = { Text(stringResource(R.string.receive_discard_title)) },
    text = { Text(stringResource(R.string.receive_discard_text, name)) },
    confirmButton = {
        TextButton({
            onConfirm()
            onDismiss()
        }) { Text(stringResource(R.string.receive_discard)) }
    },
    dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
)
