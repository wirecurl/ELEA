package elea.android.ui.photos.copies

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
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.ui.Modifier
import androidx.compose.ui.keepScreenOn
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.withResumed
import elea.android.R
import elea.android.ui.photos.Labels
import elea.android.ui.photos.chooserOf
import elea.android.ui.photos.edit.unlessRefused
import elea.store.COPYING_SINCE
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.launch

/** Whether the server of the [library] makes copies. One that did not when it was last asked is asked again. */
@Composable
internal fun makesCopies(library: Library): Boolean {
    val level by library.serverCopying.level.collectAsStateWithLifecycle()
    LaunchedEffect(library) { if (level < COPYING_SINCE) unlessRefused { library.serverCopying.refresh() } }
    return level >= COPYING_SINCE
}

/** Goes on while the phone is turned, and ends with the page. */
private class RetainedCopying(
    library: Library,
) : RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    val copying = Copying(work, copiesOf(library), library.shared)

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() {
        copying.dismiss()
        work.cancel()
    }

    override fun onUnused() = work.cancel()
}

@Composable
internal fun rememberCopying(library: Library): Copying = retain(library) { RetainedCopying(library) }.copying

/** Asks for what [copying] needs to know, shows how far it is, and Android's choice of apps for the copies. */
@Composable
internal fun CopiesDialogs(
    copying: Copying,
    library: Library,
    labels: Labels,
    onShared: () -> Unit,
) {
    when (val state = copying.state) {
        is Copying.State.Asking -> {
            CopiesSheet(state, library, labels, copying::order, copying::dismiss)
        }

        is Copying.State.Making -> {
            // By quarters, as nobody wants to hear every single one.
            val quarter = if (state.total == 0) 0 else state.done * 4 / state.total * 25
            val announced = stringResource(R.string.copies_percent, labels.number(quarter))
            ProgressDialog(
                labels.count(R.plurals.copies_making, state.total),
                { if (state.total == 0) 0f else state.done.toFloat() / state.total },
                onCancel = copying::dismiss,
            ) {
                if (state.total > 1) {
                    Text(
                        stringResource(R.string.copies_progress, labels.number(state.done), labels.number(state.total)),
                        Modifier.semantics {
                            contentDescription = announced
                            liveRegion = LiveRegionMode.Polite
                        },
                    )
                }
                Text(stringResource(R.string.copies_stay))
            }
        }

        is Copying.State.Fetching -> {
            ProgressDialog(
                labels.count(R.plurals.copies_fetching, state.items),
                { (state.item - 1f) / state.items },
                onCancel = copying::dismiss,
            ) {
                Text(
                    stringResource(
                        R.string.share_fetching_unknown,
                        labels.number(state.item),
                        labels.number(state.items),
                        labels.bytes(state.bytes),
                    ),
                )
            }
        }

        is Copying.State.Ready -> {
            HandOver(state, copying, labels, onShared)
        }

        is Copying.State.Failed -> {
            Failed(state, labels, copying::retry, copying::dismiss)
        }

        null -> {}
    }
}

/** How far it is, or only that something goes on as long as there is no [progress] to tell. */
@Composable
private fun ProgressDialog(
    title: String,
    progress: () -> Float,
    onCancel: () -> Unit,
    content: @Composable () -> Unit,
) = AlertDialog(
    onDismissRequest = onCancel,
    // With the screen off Android stops the app before long, and the server gives the copies up.
    modifier = Modifier.keepScreenOn(),
    // A touch beside it is no reason to give up what took long.
    properties = DialogProperties(dismissOnClickOutside = false),
    title = { Text(title) },
    text = {
        Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
            if (progress() > 0) {
                LinearProgressIndicator(progress, Modifier.fillMaxWidth())
            } else {
                LinearProgressIndicator(Modifier.fillMaxWidth())
            }
            content()
        }
    },
    confirmButton = { TextButton(onCancel) { Text(stringResource(R.string.cancel)) } },
)

/** Gives the copies to another app, after saying so if some are missing: whoever sent ten must not send nine unawares. */
@Composable
private fun HandOver(
    ready: Copying.State.Ready,
    copying: Copying,
    labels: Labels,
    onShared: () -> Unit,
) {
    val context = LocalContext.current
    val lifecycle = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()
    val shared by rememberUpdatedState(onShared)
    val handOver =
        suspend {
            // Android lets no app open another from the background, where this one may be by now.
            lifecycle.withResumed { context.startActivity(chooserOf(context, ready.files)) }
            copying.handedOver()
            shared()
        }
    if (ready.failed == 0) {
        LaunchedEffect(ready) { handOver() }
        return
    }
    AlertDialog(
        onDismissRequest = copying::dismiss,
        properties = DialogProperties(dismissOnClickOutside = false),
        title = { Text(stringResource(R.string.copies_incomplete)) },
        text = { Text(labels.count(R.plurals.copies_some, ready.failed)) },
        confirmButton = {
            TextButton({ scope.launch { handOver() } }) { Text(stringResource(R.string.action_send)) }
        },
        dismissButton = { TextButton(copying::dismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

@Composable
private fun Failed(
    failed: Copying.State.Failed,
    labels: Labels,
    onRetry: () -> Unit,
    onDismiss: () -> Unit,
) {
    val mayHelp = failed.problem != Copying.Problem.GONE
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.share_failed)) },
        text = { Text(failed.problem.text(failed.isFullSize, failed.count, labels)) },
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

/** What went wrong with this [count] of copies, and that a smaller size would do if they were to have the full one. */
@Composable
internal fun Copying.Problem.text(
    isFullSize: Boolean,
    count: Int,
    labels: Labels,
): String {
    val told =
        when (this) {
            Copying.Problem.OFFLINE -> stringResource(R.string.copies_failed_offline)
            Copying.Problem.SERVER -> stringResource(R.string.copies_failed_server)
            Copying.Problem.SERVER_FULL -> stringResource(R.string.copies_failed_server_full)
            Copying.Problem.ORIGINALS_AWAY -> stringResource(R.string.problem_originals_away)
            Copying.Problem.TOO_LARGE -> stringResource(R.string.copies_failed_too_large)
            Copying.Problem.TOO_MANY_ORDERS -> stringResource(R.string.copies_failed_too_many_orders)
            Copying.Problem.TEXT_NOT_DRAWN -> stringResource(R.string.copies_text_not_drawn)
            Copying.Problem.PHONE_FULL -> stringResource(R.string.copies_failed_phone_full)
            Copying.Problem.GONE -> stringResource(R.string.share_failed_gone)
            Copying.Problem.VERSION_GONE -> stringResource(R.string.refused_version_gone)
            Copying.Problem.LOST -> stringResource(R.string.copies_failed_lost)
            Copying.Problem.NONE_MADE -> labels.count(R.plurals.copies_none, count)
        }
    val smaller = stringResource(R.string.copies_smaller).takeIf { isFullSize && isOfSize }
    return listOfNotNull(told, smaller).joinToString(" ")
}
