package elea.android.ui.photos

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.round
import androidx.compose.ui.window.PopupProperties
import elea.android.R
import elea.android.ui.components.EleaIcon

/** The menu of the photo with this [key], and where on the page a finger asked for it. */
internal data class MenuAt(
    val key: Long,
    val point: Offset,
)

/** What belongs together in the menu of a photo, in the order of the web app. */
private val Groups =
    listOf(
        listOf(Action.SLIDESHOW, Action.COMPARE, Action.COMPARE_NEARBY),
        listOf(
            Action.FAVOURITE,
            Action.UNFAVOURITE,
            Action.ADD_TO_ALBUM,
            Action.LABELS,
            Action.USE_AS_COVER,
            Action.RESET_COVER,
            Action.REMOVE_FROM_ALBUM,
        ),
        listOf(
            Action.EDIT,
            Action.TRIM,
            Action.TURN_LEFT,
            Action.TURN_RIGHT,
            Action.LOOK,
            Action.COPY_COLOUR,
            Action.PASTE_COLOUR,
            Action.VERSIONS,
            Action.RESET_EDIT,
        ),
        listOf(Action.CORRECT_TIME, Action.CORRECT_LOCATION, Action.CORRECT_CONTENT) +
            Action.entries.filter { it.denies != null } +
            listOf(Action.NOT_THIS_PERSON, Action.SOMEBODY_ELSE),
        listOf(Action.ARCHIVE, Action.UNARCHIVE, Action.HIDE, Action.SHARE, Action.UNSHARE, Action.SEND, Action.COPIES),
        listOf(Action.RESTORE, Action.DELETE_FROM_PHONE, Action.TRASH),
    )

private val ForPhotos =
    setOf(Action.TURN_LEFT, Action.TURN_RIGHT, Action.LOOK, Action.COPY_COLOUR, Action.PASTE_COLOUR)

/**
 * What the menu of one photo has: the [offers] of the bar, the editor as well and, if it [isEdited], the way back. For a
 * video it leaves out what is for photos alone and has the offer to [trim] it, if any.
 */
internal fun menuOf(
    offers: List<Offer>,
    isVideo: Boolean,
    isEdited: Boolean,
    trim: Offer? = null,
): List<List<Offer>> {
    val back = Offer(Action.RESET_EDIT).takeIf { isEdited }
    val turn = offers.firstOrNull { it.action == Action.TURN_LEFT }
    val all =
        when {
            turn == null -> {
                offers
            }

            isVideo -> {
                offers.filter { it.action !in ForPhotos } + listOfNotNull(trim, back)
            }

            else -> {
                offers + Offer(Action.EDIT, turn.obstacle) + listOfNotNull(back)
            }
        }
    return Groups
        .map { group -> group.mapNotNull { action -> all.firstOrNull { it.action == action } } }
        .filter(List<Offer>::isNotEmpty)
}

/**
 * The menu of the photo a long press picked. A finger beside it closes it and does what it does without a menu, so that
 * who wants to pick more just goes on.
 */
@Composable
internal fun PhotoMenu(
    at: MenuAt?,
    groups: List<List<Offer>>,
    onOpen: () -> Unit,
    onAction: (Action) -> Unit,
    onDismiss: () -> Unit,
) {
    // Keeps its place and items while it fades.
    var last by remember { mutableStateOf<Pair<MenuAt, List<List<Offer>>>?>(null) }
    if (at != null) last = at to groups
    val (place, shown) = last ?: return
    BackHandler(at != null, onDismiss)
    Box(Modifier.offset { place.point.round() }) {
        // A screen reader finds only a menu that takes the focus.
        val properties = PopupProperties(focusable = accessibilityServiceRuns())
        DropdownMenu(at != null, onDismiss, properties = properties) {
            DropdownMenuItem(
                text = { Text(stringResource(R.string.tile_open)) },
                leadingIcon = { EleaIcon(R.drawable.lucide_maximize, null, size = 20.dp) },
                onClick = {
                    onDismiss()
                    onOpen()
                },
            )
            shown.forEach { group ->
                // Other ways to look at the photo, so they belong to opening it.
                if (group.first().action != Action.SLIDESHOW) HorizontalDivider()
                group.forEach { offer ->
                    OfferItem(offer) {
                        onDismiss()
                        onAction(offer.action)
                    }
                }
            }
        }
    }
}
