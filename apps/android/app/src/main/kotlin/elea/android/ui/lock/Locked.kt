package elea.android.ui.lock

import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.retain.retainRetainedValuesStoreRegistry
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LifecycleResumeEffect
import elea.android.R
import elea.android.lock.AppLock
import elea.android.ui.backup.rememberOnResume
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.MainButton
import elea.android.ui.components.Readable
import elea.android.ui.components.announced

/** Keeps what is behind the lock apart from the lock itself. */
private const val BEHIND = "behind"

/**
 * Shows [content], or in its place that the [lock] holds. Until that opens there is nothing of the content, not even
 * below or in a dialog. Then it is as it was, as after a turn of the screen.
 */
@Composable
internal fun Locked(
    lock: AppLock,
    content: @Composable () -> Unit,
) {
    val states = rememberSaveableStateHolder()
    val values = retainRetainedValuesStoreRegistry()
    if (lock.isLocked) {
        LockPage(lock)
    } else {
        states.SaveableStateProvider(BEHIND) { values.LocalRetainedValuesStoreProvider(BEHIND, content) }
    }
}

@Composable
private fun LockPage(lock: AppLock) {
    val activity = LocalActivity.current
    // The pages that are not there must not go back either.
    BackHandler { activity?.moveTaskToBack(true) }
    LifecycleResumeEffect(lock) {
        lock.unlockByItself()
        onPauseOrDispose {}
    }
    val holds = rememberOnResume { lock.holds }
    val name = stringResource(R.string.app_name)
    val title = stringResource(if (holds) R.string.lock_title else R.string.lock_loose_title, name)
    Box(Modifier.fillMaxSize().safeDrawingPadding().semantics { paneTitle = title }, Alignment.Center) {
        Readable(Modifier.verticalScroll(rememberScrollState())) {
            Column(
                Modifier.padding(horizontal = 20.dp, vertical = 24.dp),
                Arrangement.spacedBy(16.dp),
                Alignment.CenterHorizontally,
            ) {
                val icon = if (holds) R.drawable.lucide_lock else R.drawable.lucide_lock_open
                EleaIcon(icon, null, size = 40.dp, tint = MaterialTheme.colorScheme.primary)
                Text(
                    title,
                    Modifier.semantics { heading() },
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.headlineSmall,
                )
                if (holds) Holding(lock) else Loose(lock, name)
            }
        }
    }
}

@Composable
private fun Holding(lock: AppLock) {
    lock.problem?.let {
        Text(
            it,
            Modifier.announced(),
            color = MaterialTheme.colorScheme.error,
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyLarge,
        )
    }
    MainButton(stringResource(R.string.lock_open), enabled = !lock.isAsking, onClick = lock::unlock)
}

/** The phone has nothing left to ask for, and nobody is to lose their photos by that. */
@Composable
private fun Loose(
    lock: AppLock,
    name: String,
) {
    val context = LocalContext.current
    Text(
        stringResource(R.string.lock_loose_text),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        textAlign = TextAlign.Center,
        style = MaterialTheme.typography.bodyLarge,
    )
    MainButton(stringResource(R.string.lock_loose_open, name), onClick = lock::unlock)
    TextButton(context::openScreenLockSettings) { Text(stringResource(R.string.lock_set_up)) }
}
