package elea.android.ui.backup

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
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
            items(failed, key = { "${it.key.volume}/${it.key.id}" }) { FailedRow(it) { backup.retry(it.key) } }
        }
    }
}

@Composable
private fun FailedRow(
    file: FailedFile,
    onRetry: () -> Unit,
) {
    val retryThis = stringResource(R.string.backup_failed_retry_file, file.name)
    RowGroup {
        GroupRow(
            file.name,
            summary = reason(file.reason),
            trailing = {
                TextButton(onRetry, Modifier.semantics { contentDescription = retryThis }) {
                    Text(stringResource(R.string.backup_failed_retry))
                }
            },
        )
    }
}

@Composable
private fun reason(code: String): String =
    when (code) {
        "payload_too_large", "http_413" -> stringResource(R.string.backup_failed_too_large)
        "unsupported_media" -> stringResource(R.string.backup_failed_unsupported)
        else -> stringResource(R.string.backup_failed_other, code)
    }
