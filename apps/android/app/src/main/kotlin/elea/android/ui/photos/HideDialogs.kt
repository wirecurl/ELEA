package elea.android.ui.photos

import android.app.Activity
import android.content.res.Resources
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.IntentSenderRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import elea.android.R
import elea.android.ui.space.questionAbout
import elea.store.HidingFacts
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.withContext

/** Asks what [hidings] has to ask: before photos are hidden, about their files in the gallery, and then has Android ask. */
@Composable
internal fun HideDialogs(
    hidings: Hidings,
    labels: Labels,
) {
    hidings.question?.let { HideDialog(it, labels, hidings::confirm, hidings::dismiss) }
    hidings.copies?.let { CopiesDialog(it, labels) }
    AndroidQuestion(hidings)
}

@Composable
private fun HideDialog(
    question: HideQuestion,
    labels: Labels,
    onConfirm: (move: Boolean) -> Unit,
    onDismiss: () -> Unit,
) {
    val facts = question.facts
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(labels.count(R.plurals.hide_title, question.keys.size)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                Text(stringResource(R.string.hide_text))
                if (facts == null) {
                    Row(
                        horizontalArrangement = Arrangement.spacedBy(12.dp),
                        verticalAlignment = Alignment.CenterVertically,
                    ) {
                        CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
                        Text(stringResource(R.string.hide_checking))
                    }
                } else {
                    consequences(facts, labels).forEach { Text(it) }
                }
            }
        },
        confirmButton = {
            if (facts != null && facts.contributed.isNotEmpty()) {
                TextButton({ onConfirm(true) }) { Text(stringResource(R.string.hide_move), textAlign = TextAlign.End) }
            }
            TextButton({ onConfirm(false) }, enabled = facts != null) { Text(stringResource(R.string.action_hide)) }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
private fun consequences(
    facts: HidingFacts,
    labels: Labels,
): List<String> {
    val leaving = facts.leavingAlbums
    return listOfNotNull(
        labels.count(R.plurals.hide_along, facts.along).takeIf { facts.along > 0 },
        labels.count(R.plurals.hide_shared, facts.inSharedLibrary).takeIf { facts.inSharedLibrary > 0 },
        when (leaving) {
            null -> stringResource(R.string.hide_offline)
            0 -> null
            else -> labels.count(R.plurals.hide_leaving, leaving)
        },
    )
}

@Composable
private fun CopiesDialog(
    question: CopiesQuestion,
    labels: Labels,
) {
    AlertDialog(
        onDismissRequest = question::keep,
        title = { Text(stringResource(R.string.hide_copies_title)) },
        text = {
            val kept = stringResource(R.string.hide_copies_kept, stringResource(R.string.app_name))
            Text("${labels.count(R.plurals.hide_copies_text, question.files)}\n\n$kept")
        },
        confirmButton = {
            val label = if (question.isChecking) R.string.hide_copies_checking else R.string.hide_copies_delete
            TextButton(question::delete, enabled = !question.isChecking) { Text(stringResource(label)) }
        },
        dismissButton = { TextButton(question::keep) { Text(stringResource(R.string.hide_copies_keep)) } },
    )
}

@Composable
private fun AndroidQuestion(hidings: Hidings) {
    // Nothing is ever offered before.
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.R) return
    val resolver = LocalContext.current.contentResolver
    val launcher =
        rememberLauncherForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) {
            hidings.answered(it.resultCode == Activity.RESULT_OK)
        }
    val deletion = hidings.deletion
    LaunchedEffect(deletion) {
        if (deletion == null) return@LaunchedEffect
        val question = withContext(Dispatchers.IO) { resolver.questionAbout(deletion.files) }
        hidings.shown()
        if (question != null) {
            launcher.launch(IntentSenderRequest.Builder(question.intentSender).build())
        } else {
            hidings.answered(false)
        }
    }
}

private fun HideMade.text(
    resources: Resources,
    labels: Labels,
): String {
    val done = labels.count(R.plurals.hide_done, many)
    return if (staysOnPhone) "$done ${resources.getString(R.string.hide_done_copies)}" else done
}

/** Tells in [messages] what was hidden, and takes it back if the user wants that. */
@Composable
internal fun HideOutcomes(
    hidings: Hidings,
    messages: SnackbarHostState,
    labels: Labels,
) {
    val resources = LocalResources.current
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(hidings, messages, resources, lifecycle) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            // The next one takes the place of the one before.
            hidings.made.collectLatest {
                val answer =
                    messages.showSnackbar(
                        it.text(resources, labels),
                        resources.getString(R.string.undo),
                        duration = SnackbarDuration.Long,
                    )
                if (answer == SnackbarResult.ActionPerformed) hidings.undo(it)
            }
        }
    }
}
