package elea.android.ui.backup

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.components.CheckRow
import elea.android.ui.components.Page
import elea.android.ui.components.Readable
import elea.android.ui.components.RowGroup
import elea.android.ui.components.pageScroll
import elea.backup.Backup
import elea.backup.BackupSettings
import elea.media.CAMERA_FOLDER
import elea.media.Folder

@Composable
fun BackupFoldersPage(
    backup: Backup,
    nav: Nav,
) {
    val settings by backup.settings.collectAsStateWithLifecycle()
    FolderPage(backup, settings, nav::back)
}

/** The folders with media, to choose from. During the setup, [onStart] goes on from here and [target] says where to. */
@Composable
internal fun FolderPage(
    backup: Backup,
    settings: BackupSettings,
    onBack: () -> Unit,
    target: String? = null,
    onStart: (() -> Unit)? = null,
) {
    val revision by backup.revision.collectAsStateWithLifecycle()
    val found by produceState<List<Folder>?>(null, backup, revision) { value = backup.folders() }
    val list = rememberLazyListState()
    Page(stringResource(R.string.backup_folders), list.pageScroll(), onBack = onBack) { covered ->
        val folders = found ?: return@Page
        // Chosen folders stay in the list when they are empty, the camera's in any case.
        val empty = (settings.folders + CAMERA_FOLDER - folders.map { it.path }.toSet()).map { Folder(it, 0, 0) }
        LazyColumn(Modifier.fillMaxSize(), list, covered) {
            item {
                Readable {
                    Text(
                        stringResource(R.string.backup_folders_text),
                        Modifier.fillMaxWidth().padding(horizontal = 20.dp).padding(bottom = 16.dp),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyLarge,
                    )
                }
            }
            // The camera's folder is chosen already, so the way on comes before a long list of others.
            onStart?.let {
                item {
                    Readable {
                        Column(
                            Modifier.padding(horizontal = 20.dp).padding(bottom = 20.dp),
                            Arrangement.spacedBy(16.dp),
                        ) {
                            target?.let { Text(it, style = MaterialTheme.typography.bodyLarge) }
                            Button(
                                it,
                                Modifier.fillMaxWidth().heightIn(min = 52.dp),
                                enabled = settings.folders.isNotEmpty(),
                            ) { Text(stringResource(R.string.backup_start)) }
                        }
                    }
                }
            }
            item {
                RowGroup {
                    (empty + folders).sortedBy { it.path != CAMERA_FOLDER }.forEach { folder ->
                        FolderRow(folder, folder.path in settings.folders) { chosen ->
                            backup.change {
                                it.copy(folders = if (chosen) it.folders + folder.path else it.folders - folder.path)
                            }
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun FolderRow(
    folder: Folder,
    chosen: Boolean,
    onChange: (Boolean) -> Unit,
) {
    val count = counted(folder.photos, folder.videos)
    // Folders of the same name differ by their path.
    val summary = if (folder.path == CAMERA_FOLDER) count else "$count\n${folder.path.trimEnd('/')}"
    CheckRow(folderName(folder.path), summary, chosen, onChange = onChange)
}
