package elea.android.ui.photos

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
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
        when (problem) {
            Problem.OFFLINE -> Trouble(R.string.sync_offline, R.string.sync_offline_text)
            Problem.SERVER -> Trouble(R.string.sync_server, R.string.sync_server_text)
            Problem.STORAGE -> Trouble(R.string.sync_storage, R.string.sync_storage_text)
            null -> null
        }

/** A few words to float over a page; with [onRetry] they tell of something that failed. */
internal data class Notice(
    @StringRes val text: Int,
    val onRetry: (() -> Unit)? = null,
)

/**
 * Tells over the photos the [notice], what keeps them from being up to date, or how far the first sync is with [size]
 * of them there.
 */
@Composable
internal fun StatusPill(
    status: SyncStatus,
    size: Int?,
    labels: Labels,
    modifier: Modifier = Modifier,
    notice: Notice? = null,
) {
    val trouble = status.trouble
    val texts =
        when {
            notice != null -> {
                listOf(stringResource(notice.text))
            }

            trouble != null -> {
                val waiting = labels.count(R.plurals.sync_waiting, status.waiting).takeIf { status.waiting > 0 }
                listOfNotNull(stringResource(trouble.title), waiting)
            }

            !status.complete -> {
                listOfNotNull(stringResource(R.string.sync_first), size?.let(labels::number))
            }

            else -> {
                emptyList()
            }
        }
    val fails = if (notice != null) notice.onRetry != null else trouble != null
    Pill(texts.joinToString(" · ").ifEmpty { null }, modifier, fails, onRetry = notice?.onRetry)
}

/** Shows [text] while there is some; [fails] when it tells of something that failed, [isLocal] of what is only here. */
@Composable
internal fun Pill(
    text: String?,
    modifier: Modifier = Modifier,
    fails: Boolean = false,
    isLocal: Boolean = false,
    onRetry: (() -> Unit)? = null,
) {
    // Keeps its last text while it fades.
    var last by remember { mutableStateOf(text.orEmpty()) }
    if (text != null) last = text
    AnimatedVisibility(text != null, modifier, enter = fadeIn(), exit = fadeOut()) {
        Surface(
            Modifier.semantics { if (fails) liveRegion = LiveRegionMode.Polite },
            shape = CircleShape,
            color = MaterialTheme.colorScheme.inverseSurface,
            contentColor = MaterialTheme.colorScheme.inverseOnSurface,
        ) {
            Row(
                Modifier.padding(start = 14.dp, end = if (onRetry == null) 14.dp else 4.dp),
                Arrangement.spacedBy(8.dp),
                Alignment.CenterVertically,
            ) {
                if (fails || isLocal) EleaIcon(R.drawable.lucide_cloud_off, null, size = 16.dp)
                Text(
                    last,
                    Modifier.weight(1f, fill = false).padding(vertical = 8.dp),
                    style = MaterialTheme.typography.labelLarge,
                )
                if (onRetry != null) {
                    val colours =
                        ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.inversePrimary)
                    TextButton(onRetry, colors = colours) { Text(stringResource(R.string.try_again)) }
                }
            }
        }
    }
}

/** What a page says that has nothing to show. */
internal data class Absence(
    @DrawableRes val icon: Int,
    @StringRes val title: Int,
    @StringRes val text: Int,
)

internal val TimelineView.absence: Absence
    get() =
        when (this) {
            TimelineView.LIBRARY -> {
                Absence(R.drawable.lucide_images, R.string.photos_empty_title, R.string.photos_empty_text)
            }

            TimelineView.FAVOURITES -> {
                Absence(R.drawable.lucide_heart, R.string.favourites_empty_title, R.string.favourites_empty_text)
            }

            TimelineView.ARCHIVE -> {
                Absence(R.drawable.lucide_archive, R.string.archive_empty_title, R.string.archive_empty_text)
            }

            TimelineView.TRASH -> {
                Absence(R.drawable.lucide_trash, R.string.trash_empty_title, R.string.trash_empty_text)
            }

            is TimelineView.Album -> {
                Absence(R.drawable.lucide_images, R.string.album_empty_title, R.string.album_empty_text)
            }
        }

/**
 * What stands in place of content where there is none, for which [absence] has the words and [action] the first step, or
 * none yet.
 */
@Composable
internal fun Empty(
    absence: Absence,
    status: SyncStatus,
    scroll: ScrollState,
    contentPadding: PaddingValues,
    action: @Composable () -> Unit = {},
    onRetry: () -> Unit,
) {
    val trouble = status.trouble.takeIf { !status.complete }
    if (trouble != null) {
        Statement(R.drawable.lucide_cloud_off, trouble.title, trouble.text, scroll, contentPadding) {
            OutlinedButton(onRetry) { Text(stringResource(R.string.try_again)) }
        }
    } else if (!status.complete) {
        Statement(null, R.string.sync_first, R.string.sync_first_text, scroll, contentPadding)
    } else {
        Statement(absence.icon, absence.title, absence.text, scroll, contentPadding, action)
    }
}

/** Says that the phone cannot even open the store of the library, which is tried again and again meanwhile. */
@Composable
fun StoreTrouble() =
    Statement(
        R.drawable.lucide_cloud_off,
        R.string.sync_storage,
        R.string.sync_storage_text,
        rememberScrollState(),
        WindowInsets.safeDrawing.asPaddingValues(),
    )

/** A few words in the middle of a page; without an [icon] something is still going on. */
@Composable
internal fun Statement(
    @DrawableRes icon: Int?,
    @StringRes title: Int,
    @StringRes text: Int,
    scroll: ScrollState,
    contentPadding: PaddingValues,
    action: @Composable () -> Unit = {},
) = Statement(icon, title, stringResource(text), scroll, contentPadding, action)

@Composable
internal fun Statement(
    @DrawableRes icon: Int?,
    @StringRes title: Int,
    text: String,
    scroll: ScrollState,
    contentPadding: PaddingValues,
    action: @Composable () -> Unit = {},
) {
    Column(
        // Scrolls so that large text fits, and so that it can be pulled to refresh.
        Modifier
            .fillMaxSize()
            .verticalScroll(scroll)
            .padding(contentPadding)
            .padding(horizontal = 40.dp, vertical = 32.dp),
        Arrangement.spacedBy(12.dp, Alignment.CenterVertically),
        Alignment.CenterHorizontally,
    ) {
        if (icon == null) {
            CircularProgressIndicator()
        } else {
            EleaIcon(icon, null, size = 36.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Text(
            stringResource(title),
            Modifier.semantics { heading() },
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.titleLarge,
        )
        Text(
            text,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyLarge,
        )
        action()
    }
}
