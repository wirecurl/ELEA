package elea.android.ui.photos

import android.content.ClipData
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.Uri
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.core.content.FileProvider
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.withResumed
import elea.android.R
import elea.android.ShareActivity
import elea.media.MediaKind
import elea.media.MediaStoreIndex
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel

/** Goes on while the phone is turned, and ends with the page. */
private class RetainedSharing(
    library: Library,
) : RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    val sharing = Sharing(work, originalsOf(library), library.shared)

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

@Composable
internal fun rememberSharing(library: Library): Sharing = retain(library) { RetainedSharing(library) }.sharing

/** Shows how far [sharing] is, and Android's choice of apps once the files are ready. */
@Composable
internal fun ShareDialog(
    sharing: Sharing,
    labels: Labels,
    onShared: () -> Unit,
) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current
    val shared by rememberUpdatedState(onShared)
    val state = sharing.state
    LaunchedEffect(state) {
        if (state !is Sharing.State.Ready) return@LaunchedEffect
        // Android lets no app open another from the background, where this one may be by now.
        lifecycle.withResumed { context.startActivity(chooserOf(context, state.files)) }
        sharing.dismiss()
        shared()
    }
    when (state) {
        is Sharing.State.Fetching -> {
            Fetching(state, labels, sharing::dismiss)
        }

        is Sharing.State.Failed -> {
            Failed(state.problem, labels, sharing::retry, sharing::dismiss)
        }

        is Sharing.State.Ready, null -> {}
    }
}

@Composable
private fun Fetching(
    state: Sharing.State.Fetching,
    labels: Labels,
    onCancel: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onCancel,
        // A touch beside it is no reason to begin a long download anew.
        properties = DialogProperties(dismissOnClickOutside = false),
        title = { Text(stringResource(if (state.isWaiting) R.string.share_waiting else R.string.share_fetching)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                val total = state.total
                if (total == null || state.isWaiting) {
                    LinearProgressIndicator(Modifier.fillMaxWidth())
                } else {
                    LinearProgressIndicator(
                        progress = { if (total == 0L) 0f else state.bytes.toFloat() / total },
                        modifier = Modifier.fillMaxWidth(),
                    )
                }
                if (state.isWaiting) return@Column Text(stringResource(R.string.share_waiting_text))
                Text(
                    stringResource(
                        if (total == null) R.string.share_fetching_unknown else R.string.share_fetching_progress,
                        labels.number(state.item),
                        labels.number(state.items),
                        labels.bytes(state.bytes),
                        total?.let(labels::bytes).orEmpty(),
                    ),
                )
            }
        },
        confirmButton = { TextButton(onCancel) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
private fun Failed(
    problem: Sharing.Problem,
    labels: Labels,
    onRetry: () -> Unit,
    onDismiss: () -> Unit,
) {
    val text =
        when (problem) {
            Sharing.Problem.TOO_MANY -> stringResource(R.string.share_failed_too_many, labels.number(Sharing.MOST))
            Sharing.Problem.OFFLINE -> stringResource(R.string.share_failed_offline)
            Sharing.Problem.SERVER -> stringResource(R.string.share_failed_server)
            Sharing.Problem.ORIGINALS_AWAY -> stringResource(R.string.problem_originals_away)
            Sharing.Problem.STORAGE -> stringResource(R.string.share_failed_storage)
            Sharing.Problem.GONE -> stringResource(R.string.share_failed_gone)
            Sharing.Problem.NOT_DRAWN -> stringResource(R.string.share_failed_not_drawn)
            Sharing.Problem.NOT_ALLOWED -> stringResource(R.string.share_failed_downloads)
            Sharing.Problem.PART_OFFLINE -> stringResource(R.string.share_failed_part_offline)
            Sharing.Problem.PART_NOT_MADE -> stringResource(R.string.share_failed_part_not_made)
        }
    val mayHelp = problem !in setOf(Sharing.Problem.TOO_MANY, Sharing.Problem.GONE, Sharing.Problem.NOT_ALLOWED)
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.share_failed)) },
        text = { Text(text) },
        confirmButton = {
            if (mayHelp) {
                TextButton(onRetry) { Text(stringResource(R.string.try_again)) }
            } else {
                TextButton(onDismiss) { Text(stringResource(R.string.viewer_close)) }
            }
        },
        dismissButton = { if (mayHelp) TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Android's choice of apps, without this one, which would only take back what it gives. */
internal fun chooserOf(
    context: Context,
    files: List<Handed>,
): Intent =
    Intent
        .createChooser(intentFor(context, files), null)
        .putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, arrayOf(ComponentName(context, ShareActivity::class.java)))

private fun intentFor(
    context: Context,
    files: List<Handed>,
): Intent {
    val uris = files.map { it.uri(context) }
    val type = commonType(files.map { it.mimeType })
    val intent =
        if (uris.size == 1) {
            Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris.first())
        } else {
            Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, ArrayList(uris))
        }
    // The permission to read goes along only with what is in the clip data.
    val clip = ClipData(null, arrayOf(type), ClipData.Item(uris.first()))
    uris.drop(1).forEach { clip.addItem(ClipData.Item(it)) }
    intent.clipData = clip
    return intent.setType(type).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
}

private fun Handed.uri(context: Context): Uri =
    when (this) {
        is Handed.Own -> MediaStoreIndex.uriOf(file.media, file.kind)
        is Handed.Saved -> FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    }

private val Handed.mimeType: String
    get() =
        when (this) {
            is Handed.Own -> file.mimeType ?: if (file.kind == MediaKind.VIDEO) "video/*" else "image/*"
            is Handed.Saved -> mimeType
        }
