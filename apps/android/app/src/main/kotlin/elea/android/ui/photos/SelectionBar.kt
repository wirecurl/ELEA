package elea.android.ui.photos

import androidx.annotation.DrawableRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.store.Change
import elea.store.Timeline
import elea.store.TimelineView

/** A bar that floats over the photos. */
@Composable
internal fun FloatingBar(
    modifier: Modifier = Modifier,
    content: @Composable RowScope.() -> Unit,
) {
    Surface(
        modifier,
        shape = RoundedCornerShape(28.dp),
        color = MaterialTheme.colorScheme.surfaceContainer.copy(alpha = 0.94f),
        contentColor = MaterialTheme.colorScheme.onSurface,
        border = BorderStroke(1.dp, MaterialTheme.colorScheme.outlineVariant),
        shadowElevation = 3.dp,
    ) {
        Row(
            Modifier.heightIn(min = 56.dp).padding(horizontal = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
            content = content,
        )
    }
}

/** What a picked photo is, as far as the actions depend on it. */
internal data class Picked(
    val count: Int,
    val allFavourites: Boolean,
    val anyShared: Boolean,
)

/** Sums up the photos of [timeline] that [has] tells of; null without any. */
internal inline fun pickedOf(
    timeline: Timeline,
    has: (Int) -> Boolean,
): Picked? {
    var count = 0
    var favourites = 0
    var shared = false
    for (index in 0 until timeline.size) {
        if (!has(index)) continue
        count += 1
        if (timeline.isFavourite(index)) favourites += 1
        shared = shared || timeline.isShared(index)
    }
    return if (count == 0) null else Picked(count, favourites == count, shared)
}

/** What can be done with photos in [view], in the order of the bar. */
internal fun changesFor(
    view: TimelineView,
    allFavourites: Boolean,
): List<Change> {
    val favourite = if (allFavourites) Change.UNFAVOURITE else Change.FAVOURITE
    return when (view) {
        TimelineView.LIBRARY, TimelineView.FAVOURITES -> listOf(favourite, Change.ARCHIVE, Change.TRASH)
        TimelineView.ARCHIVE -> listOf(favourite, Change.UNARCHIVE, Change.TRASH)
        TimelineView.TRASH -> listOf(Change.RESTORE)
    }
}

@Composable
internal fun ChangeButton(
    change: Change,
    onClick: () -> Unit,
) {
    val (icon, label) =
        when (change) {
            Change.FAVOURITE -> R.drawable.lucide_heart to R.string.action_favourite
            Change.UNFAVOURITE -> R.drawable.lucide_heart_off to R.string.action_unfavourite
            Change.ARCHIVE -> R.drawable.lucide_archive to R.string.action_archive
            Change.UNARCHIVE -> R.drawable.lucide_archive_restore to R.string.action_unarchive
            Change.TRASH -> R.drawable.lucide_trash to R.string.action_trash
            Change.RESTORE -> R.drawable.lucide_rotate_ccw to R.string.action_restore
        }
    BarButton(icon, stringResource(label), onClick)
}

@Composable
internal fun BarButton(
    @DrawableRes icon: Int,
    label: String,
    onClick: () -> Unit,
) {
    IconButton(onClick) { Icon(painterResource(icon), label) }
}

/** The bar for picked photos: how many there are, and what can be done with them. */
@Composable
internal fun SelectionBar(
    picked: Picked,
    view: TimelineView,
    labels: Labels,
    onClear: () -> Unit,
    onChange: (Change) -> Unit,
    modifier: Modifier = Modifier,
) {
    FloatingBar(modifier) {
        BarButton(R.drawable.lucide_x, stringResource(R.string.selection_clear), onClear)
        Text(
            labels.count(R.plurals.selection_count, picked.count),
            Modifier.weight(1f).padding(horizontal = 4.dp).semantics { liveRegion = LiveRegionMode.Polite },
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.titleSmall,
        )
        changesFor(view, picked.allFavourites).forEach { change -> ChangeButton(change) { onChange(change) } }
    }
}

@Composable
internal fun TrashDialog(
    picked: Picked,
    labels: Labels,
    onConfirm: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(labels.count(R.plurals.trash_confirm_title, picked.count)) },
        text = {
            Text(
                stringResource(
                    if (picked.anyShared) R.string.trash_confirm_shared else R.string.trash_confirm_personal,
                ),
            )
        },
        confirmButton = { TextButton(onConfirm) { Text(stringResource(R.string.action_trash)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.action_cancel)) } },
    )
}
