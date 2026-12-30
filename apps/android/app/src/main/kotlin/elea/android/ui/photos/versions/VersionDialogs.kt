package elea.android.ui.photos.versions

import android.content.res.Resources
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.components.NameDialog
import elea.android.ui.photos.Labels
import elea.store.PhotoVersion

/** Asks for the name to keep a state in this [colour] under. */
@Composable
internal fun KeepVersionDialog(
    colour: String,
    versions: List<PhotoVersion>,
    labels: Labels,
    onDismiss: () -> Unit,
    onKeep: (String) -> Unit,
) {
    val resources = LocalResources.current
    val taken = versions.map { it.name }
    NameDialog(
        stringResource(R.string.version_keep),
        stringResource(R.string.version_keep_submit),
        onKeep,
        onDismiss,
        remember { VersionNaming(resources, labels).suggested(colour, taken) },
        problemOf = { newVersionNameProblem(it, taken) },
        describe = { moved(it, taken, resources) },
    )
}

/** Asks for another name of the version called [old]. */
@Composable
internal fun RenameVersionDialog(
    old: String,
    versions: List<PhotoVersion>,
    onDismiss: () -> Unit,
    onRename: (String) -> Unit,
) {
    val taken = versions.map { it.name }
    NameDialog(
        stringResource(R.string.version_rename_title),
        stringResource(R.string.save),
        onRename,
        onDismiss,
        old,
        problemOf = { renamedVersionProblem(it, old, taken) },
    )
}

/** Says that a name is taken from the state that has it. */
private fun moved(
    name: String,
    taken: Collection<String>,
    resources: Resources,
): String? = if (name in taken) resources.getString(R.string.version_moves, name) else null
