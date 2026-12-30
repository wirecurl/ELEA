package elea.android.ui.photos.versions

import android.content.res.Resources
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.components.NameDialog
import elea.android.ui.photos.Labels
import elea.store.PhotoState
import elea.store.PhotoVersion
import elea.store.VersionNames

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

/** Asks for the name to save [after] under in place of [before], which is kept too. */
@Composable
internal fun SaveVersionDialog(
    before: PhotoState,
    after: PhotoState,
    versions: List<PhotoVersion>,
    labels: Labels,
    onDismiss: () -> Unit,
    onSave: (VersionNames) -> Unit,
) {
    val resources = LocalResources.current
    val taken = versions.map { it.name }
    val names =
        remember(before, after, versions) { SavedNames(before, after, versions, VersionNaming(resources, labels)) }
    NameDialog(
        stringResource(R.string.version_save_title),
        stringResource(R.string.save),
        { onSave(names.with(it)) },
        onDismiss,
        remember { names.suggested },
        problemOf = { newVersionNameProblem(it, taken) },
        describe = { name ->
            val earlier = names.with(name).earlier
            listOfNotNull(
                if (name == names.own) null else moved(name, taken, resources),
                earlier?.let { resources.getString(R.string.version_save_earlier, it) },
            ).ifEmpty { null }?.joinToString(" ")
        },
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
