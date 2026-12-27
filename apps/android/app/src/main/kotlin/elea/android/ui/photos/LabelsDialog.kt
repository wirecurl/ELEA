package elea.android.ui.photos

import android.content.res.Resources
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.triStateToggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TriStateCheckbox
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import elea.android.R
import elea.android.ui.photos.viewer.KeywordField
import elea.android.ui.search.StarsFilter
import elea.store.LabelsRestored
import elea.store.Library
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.launch

/**
 * Asks which stars and keywords the photos [labellings] is about are to have. It says what all have and what only some
 * do, and leaves alone what is not touched.
 */
@Composable
internal fun LabelsDialog(
    labellings: Labellings,
    library: Library,
    labels: Labels,
) {
    val question = labellings.question ?: return
    // Read from the phone, so there is nothing to wait for.
    val draft = question.draft ?: return
    val change = { next: LabelDraft -> question.draft = next }
    AlertDialog(
        onDismissRequest = labellings::dismiss,
        title = { Text(stringResource(R.string.info_labels)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                Text(labels.count(R.plurals.labels_text, draft.shares.photos))
                val shown = draft.shown
                StarsFilter(shown?.takeIf { it > 0 }, shown == 0, canBeNone = true, labels) { stars, unrated ->
                    // A tap on the stars all have takes them away, one on none being chosen leaves them as they were.
                    change(draft.copy(stars = stars ?: if (unrated || shown != 0) 0 else null))
                }
                starsNote(draft, labels)?.let { Detail(it) }
                Column {
                    draft.shares.keywords.forEach { (name, count) ->
                        KeywordRow(name, draft.stateOf(name, count), noteOf(draft, name, count, labels)) {
                            change(draft.toggled(name))
                        }
                    }
                    draft.added.forEach { name ->
                        KeywordRow(name, ToggleableState.On, addedNote(draft, labels)) { change(draft.toggled(name)) }
                    }
                }
                KeywordField(library, draft.names) { change(draft.with(it)) }
            }
        },
        confirmButton = {
            TextButton(labellings::confirm, enabled = draft.change.isSet) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(labellings::dismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
private fun Detail(text: String) =
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)

@Composable
private fun KeywordRow(
    name: String,
    state: ToggleableState,
    note: String?,
    onToggle: () -> Unit,
) = Row(
    Modifier.fillMaxWidth().triStateToggleable(state, role = Role.Checkbox, onClick = onToggle).heightIn(min = 48.dp),
    Arrangement.spacedBy(12.dp),
    Alignment.CenterVertically,
) {
    TriStateCheckbox(state, onClick = null)
    Column {
        Text(name, style = MaterialTheme.typography.bodyLarge)
        note?.let { Detail(it) }
    }
}

private fun LabelDraft.stateOf(
    name: String,
    count: Int,
): ToggleableState =
    when (ticked[name]) {
        true -> ToggleableState.On
        false -> ToggleableState.Off
        null -> if (count < shares.photos) ToggleableState.Indeterminate else ToggleableState.On
    }

/** So many of all, such as "on 12 of 40". */
@Composable
private fun some(
    count: Int,
    draft: LabelDraft,
    labels: Labels,
) = stringResource(R.string.labels_some, labels.number(count), labels.number(draft.shares.photos))

/** Of a single photo it goes without saying that all have or get a keyword. */
@Composable
private fun addedNote(
    draft: LabelDraft,
    labels: Labels,
): String? =
    if (draft.shares.photos > 1) stringResource(R.string.labels_added, labels.number(draft.shares.photos)) else null

@Composable
private fun noteOf(
    draft: LabelDraft,
    name: String,
    count: Int,
    labels: Labels,
): String? {
    val total = draft.shares.photos
    return when {
        draft.ticked[name] == false -> stringResource(R.string.labels_removed)
        total == 1 -> null
        count == total -> stringResource(R.string.labels_every, labels.number(total))
        draft.ticked[name] == true -> addedNote(draft, labels)
        else -> some(count, draft, labels)
    }
}

/** What the stars show nothing of: that they differ. */
@Composable
private fun starsNote(
    draft: LabelDraft,
    labels: Labels,
): String? {
    val stars = draft.shares.stars
    if (stars.size < 2) return null
    if (draft.stars != null) return stringResource(R.string.labels_rated, labels.number(draft.shares.photos))
    return labels.list(
        stars.map { (stars, count) ->
            val name =
                stars?.let { labels.count(R.plurals.rating_stars, it) } ?: stringResource(R.string.labels_unrated)
            "$name ${some(count, draft, labels)}"
        },
    )
}

/** What came of undoing, with how many could not be put back. */
internal fun LabelsRestored.text(labels: Labels): String =
    listOfNotNull(
        labels.count(R.plurals.labels_undone, back).takeIf { back > 0 },
        labels.count(R.plurals.labels_kept, kept).takeIf { kept > 0 },
    ).joinToString(" ")

/** Tells in [messages] how many photos changed, and gives them back what they had if the user wants that. */
@Composable
internal fun LabelOutcomes(
    labellings: Labellings,
    messages: SnackbarHostState,
    labels: Labels,
    onDone: () -> Unit,
) {
    val resources: Resources = LocalResources.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(labellings, messages, resources, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            launch { labellings.restored.collectLatest { messages.showSnackbar(it.text(labels)) } }
            // The next one takes the place of the one before.
            labellings.changed.collectLatest {
                onDone()
                val answer =
                    messages.showSnackbar(
                        labels.count(R.plurals.labels_done, it.count),
                        resources.getString(R.string.undo),
                        duration = SnackbarDuration.Long,
                    )
                if (answer == SnackbarResult.ActionPerformed) labellings.undo(it)
            }
        }
    }
}
