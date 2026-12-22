package elea.android.ui.photos

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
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
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.floatingGlass
import elea.store.Change
import elea.store.Timeline
import elea.store.TimelineView

/** A bar that floats over the photos. */
@Composable
internal fun FloatingBar(
    modifier: Modifier = Modifier,
    content: @Composable RowScope.() -> Unit,
) {
    Row(
        modifier.floatingGlass().heightIn(min = 60.dp).padding(horizontal = 6.dp),
        verticalAlignment = Alignment.CenterVertically,
        content = content,
    )
}

/** What a picked photo is, as far as the actions depend on it. */
internal data class Picked(
    val count: Int,
    val allFavourites: Boolean,
    val allArchived: Boolean,
    val anyShared: Boolean,
)

/** Sums up the photos of [timeline] that [has] tells of; null without any. */
internal inline fun pickedOf(
    timeline: Timeline,
    has: (Int) -> Boolean,
): Picked? {
    var count = 0
    var favourites = 0
    var archived = 0
    var shared = false
    for (index in 0 until timeline.size) {
        if (!has(index)) continue
        count += 1
        if (timeline.isFavourite(index)) favourites += 1
        if (timeline.isArchived(index)) archived += 1
        shared = shared || timeline.isShared(index)
    }
    return if (count == 0) null else Picked(count, favourites == count, archived == count, shared)
}

/** What a user can do with photos: a [change] of them, or of which albums they are in. */
internal enum class Action(
    @DrawableRes val icon: Int,
    @StringRes val label: Int,
    val change: Change? = null,
) {
    FAVOURITE(R.drawable.lucide_heart, R.string.action_favourite, Change.FAVOURITE),
    UNFAVOURITE(R.drawable.lucide_heart_off, R.string.action_unfavourite, Change.UNFAVOURITE),
    ADD_TO_ALBUM(R.drawable.lucide_square_plus, R.string.album_add_title),
    REMOVE_FROM_ALBUM(R.drawable.lucide_image_minus, R.string.album_remove),
    ARCHIVE(R.drawable.lucide_archive, R.string.action_archive, Change.ARCHIVE),
    UNARCHIVE(R.drawable.lucide_archive_arrow_up, R.string.action_unarchive, Change.UNARCHIVE),
    TRASH(R.drawable.lucide_trash, R.string.action_trash, Change.TRASH),
    RESTORE(R.drawable.lucide_rotate_ccw, R.string.action_restore, Change.RESTORE),
}

/** What can be done with [picked] photos in [view], in the order of the bar. */
internal fun actionsFor(
    view: TimelineView,
    picked: Picked,
): List<Action> {
    if (view == TimelineView.TRASH) return listOf(Action.RESTORE)
    return listOfNotNull(
        if (picked.allFavourites) Action.UNFAVOURITE else Action.FAVOURITE,
        Action.ADD_TO_ALBUM,
        Action.REMOVE_FROM_ALBUM.takeIf { view is TimelineView.Album },
        if (picked.allArchived) Action.UNARCHIVE else Action.ARCHIVE,
        Action.TRASH,
    )
}

@Composable
internal fun ActionButton(
    action: Action,
    onClick: () -> Unit,
) = BarButton(action.icon, stringResource(action.label), onClick)

@Composable
internal fun BarButton(
    @DrawableRes icon: Int,
    label: String,
    onClick: () -> Unit,
) {
    IconButton(onClick) { EleaIcon(icon, label) }
}

/** Buttons the bar for picked photos has room for on a phone, next to how many there are. */
private const val MOST_BUTTONS = 4

/** The bar for picked photos: how many there are, and what can be done with them. */
@Composable
internal fun SelectionBar(
    picked: Picked,
    view: TimelineView,
    labels: Labels,
    onClear: () -> Unit,
    onAction: (Action) -> Unit,
    modifier: Modifier = Modifier,
) {
    FloatingBar(modifier) {
        BarButton(R.drawable.lucide_x, stringResource(R.string.selection_clear), onClear)
        Count(picked.count, labels, Modifier.weight(1f).padding(horizontal = 4.dp))
        val actions = actionsFor(view, picked)
        val shown = if (actions.size > MOST_BUTTONS) MOST_BUTTONS - 1 else actions.size
        actions.take(shown).forEach { ActionButton(it) { onAction(it) } }
        if (shown < actions.size) MoreActions(actions.drop(shown), onAction)
    }
}

/** How many are picked; only the number where there is no room for more. */
@Composable
private fun Count(
    count: Int,
    labels: Labels,
    modifier: Modifier = Modifier,
) {
    val text = labels.count(R.plurals.selection_count, count)
    val style = MaterialTheme.typography.titleSmall
    val measurer = rememberTextMeasurer()
    BoxWithConstraints(modifier) {
        val fits = measurer.measure(text, style, maxLines = 1).size.width <= constraints.maxWidth
        Text(
            if (fits) text else labels.number(count),
            Modifier.semantics {
                contentDescription = text
                liveRegion = LiveRegionMode.Polite
            },
            maxLines = 1,
            style = style,
        )
    }
}

@Composable
private fun MoreActions(
    actions: List<Action>,
    onAction: (Action) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Box {
        BarButton(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.more_actions)) { open = true }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            actions.forEach { action ->
                DropdownMenuItem(
                    text = { Text(stringResource(action.label)) },
                    leadingIcon = { EleaIcon(action.icon, null, size = 20.dp) },
                    onClick = {
                        open = false
                        onAction(action)
                    },
                )
            }
        }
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
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
