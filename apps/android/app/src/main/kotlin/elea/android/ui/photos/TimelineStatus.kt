package elea.android.ui.photos

import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.store.Problem
import elea.store.SyncStatus
import elea.store.TimelineView

/** Why the library is not up to date, in a few words and in a sentence. */
private data class Trouble(
    @StringRes val title: Int,
    @StringRes val text: Int,
)

private val SyncStatus.trouble: Trouble?
    get() =
        if (signedOut) {
            Trouble(R.string.sync_signed_out, R.string.sync_signed_out_text)
        } else {
            when (problem) {
                Problem.OFFLINE -> Trouble(R.string.sync_offline, R.string.sync_offline_text)
                Problem.SERVER -> Trouble(R.string.sync_server, R.string.sync_server_text)
                Problem.STORAGE -> Trouble(R.string.sync_storage, R.string.sync_storage_text)
                null -> null
            }
        }

/** Tells over the photos what keeps them from being up to date, or how far the first sync is. */
@Composable
internal fun StatusPill(
    status: SyncStatus,
    size: Int,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    val trouble = status.trouble
    val texts =
        when {
            trouble != null -> {
                val waiting = labels.count(R.plurals.sync_waiting, status.waiting).takeIf { status.waiting > 0 }
                listOfNotNull(stringResource(trouble.title), waiting)
            }

            !status.complete -> {
                listOf(stringResource(R.string.sync_first), labels.number(size))
            }

            else -> {
                emptyList()
            }
        }
    // Keeps its last text while it fades.
    var last by remember { mutableStateOf(texts) }
    if (texts.isNotEmpty()) last = texts
    AnimatedVisibility(texts.isNotEmpty(), modifier, enter = fadeIn(), exit = fadeOut()) {
        Surface(
            Modifier.semantics { if (trouble != null) liveRegion = LiveRegionMode.Polite },
            shape = CircleShape,
            color = MaterialTheme.colorScheme.onBackground,
            contentColor = MaterialTheme.colorScheme.background,
        ) {
            Row(
                Modifier.padding(horizontal = 14.dp, vertical = 8.dp),
                Arrangement.spacedBy(8.dp),
                Alignment.CenterVertically,
            ) {
                if (trouble != null) Icon(painterResource(R.drawable.lucide_cloud_off), null, Modifier.size(16.dp))
                Text(last.joinToString(" · "), style = MaterialTheme.typography.labelLarge)
            }
        }
    }
}

/** What stands in place of photos where there are none, or none yet. */
@Composable
internal fun EmptyTimeline(
    view: TimelineView,
    status: SyncStatus,
    modifier: Modifier = Modifier,
    onRetry: () -> Unit,
) {
    val trouble = status.trouble.takeIf { !status.complete }
    val (title, text) =
        when {
            trouble != null -> {
                trouble.title to trouble.text
            }

            !status.complete -> {
                R.string.sync_first to R.string.sync_first_text
            }

            else -> {
                when (view) {
                    TimelineView.LIBRARY -> R.string.photos_empty_title to R.string.photos_empty_text
                    TimelineView.FAVOURITES -> R.string.favourites_empty_title to R.string.favourites_empty_text
                    TimelineView.ARCHIVE -> R.string.archive_empty_title to R.string.archive_empty_text
                    TimelineView.TRASH -> R.string.trash_empty_title to R.string.trash_empty_text
                }
            }
        }
    Column(
        // Scrolls so that large text fits, and so that it can be pulled to refresh.
        modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(32.dp),
        Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        if (trouble == null && !status.complete) {
            CircularProgressIndicator()
        } else {
            val icon =
                when {
                    trouble != null -> R.drawable.lucide_cloud_off
                    view == TimelineView.FAVOURITES -> R.drawable.lucide_heart
                    view == TimelineView.ARCHIVE -> R.drawable.lucide_archive
                    view == TimelineView.TRASH -> R.drawable.lucide_trash
                    else -> R.drawable.lucide_image
                }
            Icon(painterResource(icon), null, Modifier.size(40.dp), MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Text(
            stringResource(title),
            Modifier.semantics { heading() },
            color = MaterialTheme.colorScheme.onBackground,
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.titleLarge,
        )
        Text(
            stringResource(text),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyMedium,
        )
        if (trouble != null && !status.signedOut) {
            OutlinedButton(onRetry) { Text(stringResource(R.string.sync_retry)) }
        }
    }
}
