package elea.android.ui.photos

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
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
import elea.android.ui.components.IconAction
import elea.android.ui.components.floatingGlass
import elea.android.ui.photos.comparison.comparisonOf
import elea.store.Change
import elea.store.MOST_COPIES
import elea.store.PhotoContent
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

/** What the picked photos are, as far as the actions depend on it. */
internal data class Picked(
    val count: Int,
    /** How many there are with all those of the stacks among them. */
    val photos: Int,
    val allFavourites: Boolean,
    val allArchived: Boolean,
    val anyShared: Boolean,
    val allShared: Boolean,
    /** One of the shared ones is someone else's, who alone can take it out of the shared library. */
    val anyForeign: Boolean,
    val onlyOnPhone: Int,
    val videos: Int = 0,
    /** How many the user sees through an album of others alone, which can do nothing else with them. */
    val onlyInAlbum: Int = 0,
    val allRemovable: Boolean = true,
    val allSavable: Boolean = true,
)

/** Sums up the photos of [timeline], or of a [range] of it, that [has] tells of; null without any. */
internal inline fun pickedOf(
    timeline: Timeline,
    range: IntRange = 0 until timeline.size,
    has: (Int) -> Boolean,
): Picked? {
    var count = 0
    var photos = 0
    var favourites = 0
    var archived = 0
    var shared = 0
    var foreign = false
    var onlyOnPhone = 0
    var videos = 0
    var onlyInAlbum = 0
    var allRemovable = true
    var allSavable = true
    for (index in range) {
        if (!has(index)) continue
        count += 1
        photos += timeline.photos(index)
        if (timeline.isFavourite(index)) favourites += 1
        if (timeline.isArchived(index)) archived += 1
        if (timeline.isShared(index)) {
            shared += 1
            foreign = foreign || timeline.isForeign(index)
        }
        if (timeline.isOnlyOnPhone(index)) onlyOnPhone += 1
        if (timeline.isVideo(index)) videos += 1
        if (timeline.isOnlyInAlbum(index)) onlyInAlbum += 1
        timeline.entry(index)?.let {
            allRemovable = allRemovable && it.canRemove
            allSavable = allSavable && it.canSave
        }
    }
    if (count == 0) return null
    return Picked(
        count = count,
        photos = photos,
        allFavourites = favourites == count,
        allArchived = archived == count,
        anyShared = shared > 0,
        allShared = shared == count,
        anyForeign = foreign,
        onlyOnPhone = onlyOnPhone,
        videos = videos,
        onlyInAlbum = onlyInAlbum,
        allRemovable = allRemovable,
        allSavable = allSavable,
    )
}

/** What a user can do with photos: a [change] of them, one of which albums they are in, or something with the files. */
internal enum class Action(
    @DrawableRes val icon: Int,
    @StringRes val label: Int,
    val change: Change? = null,
    /** Too rare, and its icon too vague, to ever be a button of its own. */
    val onlyInMenu: Boolean = false,
    /** What it says that the photos do not show. */
    val denies: PhotoContent? = null,
) {
    FAVOURITE(R.drawable.lucide_heart, R.string.action_favourite, Change.FAVOURITE),
    UNFAVOURITE(R.drawable.lucide_heart_off, R.string.action_unfavourite, Change.UNFAVOURITE),
    SEND(R.drawable.lucide_share_2, R.string.action_send),
    COPIES(R.drawable.lucide_image_down, R.string.action_copies, onlyInMenu = true),
    EDIT(R.drawable.lucide_sliders_horizontal, R.string.action_edit),
    ADD_TO_ALBUM(R.drawable.lucide_square_plus, R.string.album_add_title),
    LABELS(R.drawable.lucide_tags, R.string.action_labels, onlyInMenu = true),
    USE_AS_COVER(R.drawable.lucide_image, R.string.album_cover_choose, onlyInMenu = true),
    RESET_COVER(R.drawable.lucide_images, R.string.album_cover_automatic, onlyInMenu = true),
    REMOVE_FROM_ALBUM(R.drawable.lucide_image_minus, R.string.album_remove),
    NOT_THIS_PERSON(R.drawable.lucide_user_x, R.string.person_not_them),
    SOMEBODY_ELSE(R.drawable.lucide_user_pen, R.string.person_somebody_else, onlyInMenu = true),
    NOT_A_DOCUMENT(R.drawable.lucide_circle_slash, R.string.content_not_document, denies = PhotoContent.DOCUMENT),
    NOT_A_RECEIPT(R.drawable.lucide_circle_slash, R.string.content_not_receipt, denies = PhotoContent.RECEIPT),
    NO_HANDWRITING(R.drawable.lucide_circle_slash, R.string.content_not_handwriting, denies = PhotoContent.HANDWRITING),
    NOT_AN_ILLUSTRATION(
        R.drawable.lucide_circle_slash,
        R.string.content_not_illustration,
        denies = PhotoContent.ILLUSTRATION,
    ),
    TRIM(R.drawable.lucide_scissors, R.string.action_trim),
    TURN_LEFT(R.drawable.lucide_rotate_ccw_square, R.string.action_turn_left, onlyInMenu = true),
    TURN_RIGHT(R.drawable.lucide_rotate_cw_square, R.string.action_turn_right, onlyInMenu = true),
    LOOK(R.drawable.lucide_swatch_book, R.string.action_look, onlyInMenu = true),
    COPY_COLOUR(R.drawable.lucide_copy, R.string.action_colour_copy, onlyInMenu = true),
    PASTE_COLOUR(R.drawable.lucide_clipboard_paste, R.string.action_colour_paste, onlyInMenu = true),
    VERSIONS(R.drawable.lucide_bookmark, R.string.versions, onlyInMenu = true),
    RESET_EDIT(R.drawable.lucide_undo_2, R.string.action_reset_edit, onlyInMenu = true),
    SLIDESHOW(R.drawable.lucide_monitor_play, R.string.slideshow, onlyInMenu = true),
    COMPARE(R.drawable.lucide_grid_2x2, R.string.action_compare, onlyInMenu = true),
    COMPARE_NEARBY(R.drawable.lucide_grid_2x2, R.string.action_compare_nearby, onlyInMenu = true),
    CORRECT_TIME(R.drawable.lucide_calendar_clock, R.string.action_correct_time, onlyInMenu = true),
    CORRECT_LOCATION(R.drawable.lucide_map_pin, R.string.action_correct_location, onlyInMenu = true),
    CORRECT_CONTENT(R.drawable.lucide_scan_search, R.string.action_correct_content, onlyInMenu = true),
    ARCHIVE(R.drawable.lucide_archive, R.string.action_archive, Change.ARCHIVE),
    UNARCHIVE(R.drawable.lucide_archive_arrow_up, R.string.action_unarchive, Change.UNARCHIVE),
    HIDE(R.drawable.lucide_eye_off, R.string.action_hide, onlyInMenu = true),
    TRASH(R.drawable.lucide_trash, R.string.action_trash, Change.TRASH),
    RESTORE(R.drawable.lucide_rotate_ccw, R.string.action_restore, Change.RESTORE),
    DELETE_FROM_PHONE(R.drawable.lucide_trash, R.string.action_delete_from_phone),
    SHARE(R.drawable.lucide_users, R.string.action_share, Change.SHARE, onlyInMenu = true),
    UNSHARE(R.drawable.lucide_user, R.string.action_unshare, Change.UNSHARE, onlyInMenu = true),
}

/** Whether it is done to all photos of the picked stacks; anything else is to the photo a stack shows as. */
internal val Action.takesStacks: Boolean
    get() =
        when (this) {
            Action.ARCHIVE, Action.UNARCHIVE, Action.TRASH, Action.SHARE, Action.UNSHARE -> true

            // They were taken together, and a stack whose photos are apart would fall into two months.
            Action.CORRECT_TIME, Action.CORRECT_LOCATION -> true

            // Of a stack, too, the page shows only the photos the person is in.
            Action.NOT_THIS_PERSON, Action.SOMEBODY_ELSE -> true

            // It takes all there is of a stack, also what the page does not show, and says so before.
            Action.HIDE -> false

            // It finds them itself, among them what is only on the phone.
            Action.COMPARE -> false

            // As a collection shows only what belongs there.
            else -> denies != null
        }

/** An [action] to offer, or what keeps it from being done. */
internal data class Offer(
    val action: Action,
    @StringRes val obstacle: Int? = null,
)

/**
 * What can be done with [picked] photos in [view], in the order of the bar; [isMember] of the shared library, and
 * [ofPerson] or [ofContent] when all of them are there for showing one or that. The server does not know what is only on
 * the phone, so with any of that among them there is only what works without it. When the photo is open [alone], its
 * information has what corrects it, one that [isEdited] can go back to its original, and a video can be trimmed where
 * the server [trims] any. Of an album photos can be [takenOut] unless it fills itself, and [cover] is what a single one
 * can do for its cover. Light and colour can be pasted once they were copied, which [hasColour] tells, and what a photo
 * was recognised as can be corrected where the server [recognises] anything. Stars and keywords are for a server that
 * [hasLabels], and copies to pass on for one that [copies]. The one open [alone] can be looked at as any of its versions
 * if it [hasVersions].
 */
internal fun actionsFor(
    view: TimelineView,
    picked: Picked,
    isMember: Boolean,
    deletesFromPhone: Boolean = PhoneDeletion.isPossible,
    ofPerson: Boolean = false,
    ofContent: PhotoContent? = null,
    alone: Boolean = false,
    isEdited: Boolean = false,
    takenOut: Boolean = view is TimelineView.Album,
    cover: Action? = null,
    hasColour: Boolean = false,
    recognises: Boolean = false,
    hasLabels: Boolean = false,
    trims: Boolean = false,
    copies: Boolean = false,
    hasVersions: Boolean = false,
): List<Offer> {
    if (view == TimelineView.TRASH) return listOf(Offer(Action.RESTORE))
    val removal =
        Offer(Action.REMOVE_FROM_ALBUM, R.string.album_remove_forbidden.takeUnless { picked.allRemovable })
            .takeIf { takenOut }
    val comparison = comparisonOf(picked)
    val ofCover = cover?.takeIf { picked.count == 1 }?.let { Offer(it) }
    if (picked.onlyInAlbum > 0) {
        return listOfNotNull(
            Offer(Action.SEND, R.string.album_downloads_forbidden.takeUnless { picked.allSavable }),
            ofCover,
            removal,
            Offer(Action.SLIDESHOW),
            comparison,
        )
    }
    // Videos among photos are left as they are.
    val onlyVideos = picked.videos == picked.count
    val trim = trimOf(picked, trims)?.takeIf { alone }
    val copying = Offer(Action.COPIES, picked.keepsFromBeingCopied).takeIf { copies }
    if (picked.onlyOnPhone > 0) {
        return listOfNotNull(
            Offer(Action.SEND),
            copying,
            Offer(Action.DELETE_FROM_PHONE).takeIf { deletesFromPhone && picked.onlyOnPhone == picked.count },
            Offer(Action.EDIT, R.string.edit_not_backed_up).takeIf { alone && !onlyVideos },
            trim,
            Offer(Action.SLIDESHOW),
            comparison,
            Offer(Action.TURN_LEFT, R.string.edit_not_backed_up).takeIf { !alone },
            Offer(Action.TURN_RIGHT, R.string.edit_not_backed_up).takeIf { !alone },
            Offer(Action.LOOK, R.string.edit_not_backed_up).takeIf { !alone },
            Offer(Action.COPY_COLOUR, R.string.edit_not_backed_up).takeIf { !alone },
            Offer(Action.PASTE_COLOUR, R.string.edit_not_backed_up).takeIf { !alone },
            Offer(Action.LABELS, R.string.labels_not_backed_up).takeIf { hasLabels && !alone },
            Offer(Action.CORRECT_TIME, R.string.correct_not_backed_up).takeIf { !alone },
            Offer(Action.CORRECT_LOCATION, R.string.correct_not_backed_up).takeIf { !alone },
            Offer(Action.HIDE, R.string.hide_not_backed_up),
            Offer(Action.SHARE, R.string.move_not_backed_up).takeIf { isMember && !picked.allShared },
        )
    }
    return listOfNotNull(
        // First, as it is what somebody picks photos for on the page of a person or of such a collection.
        Offer(Action.NOT_THIS_PERSON).takeIf { ofPerson },
        ofContent?.let { content -> Offer(Action.entries.first { it.denies == content }) },
        Offer(if (picked.allFavourites) Action.UNFAVOURITE else Action.FAVOURITE),
        Offer(Action.SEND),
        copying,
        Offer(Action.EDIT).takeIf { alone && !onlyVideos },
        trim,
        Offer(Action.ADD_TO_ALBUM),
        ofCover,
        removal,
        Offer(if (picked.allArchived) Action.UNARCHIVE else Action.ARCHIVE),
        Offer(Action.TRASH),
        Offer(Action.SOMEBODY_ELSE).takeIf { ofPerson },
        Offer(Action.LABELS).takeIf { hasLabels && !alone },
        Offer(Action.SLIDESHOW),
        comparison,
        Offer(Action.TURN_LEFT, R.string.edit_only_photos.takeIf { onlyVideos }).takeIf { !onlyVideos || !alone },
        Offer(Action.TURN_RIGHT, R.string.edit_only_photos.takeIf { onlyVideos }).takeIf { !onlyVideos || !alone },
        // The editor has the looks for the photo that is open.
        Offer(Action.LOOK, R.string.look_only_photos.takeIf { onlyVideos }).takeIf { !alone },
        Offer(Action.COPY_COLOUR, picked.keepsFromCopying).takeIf { !onlyVideos || !alone },
        Offer(Action.PASTE_COLOUR, picked.keepsFromPasting(hasColour)).takeIf { !onlyVideos || !alone },
        Offer(Action.VERSIONS).takeIf { hasVersions && alone && !onlyVideos },
        Offer(Action.RESET_EDIT).takeIf { isEdited },
        Offer(Action.CORRECT_TIME).takeIf { !alone },
        Offer(Action.CORRECT_LOCATION).takeIf { !alone },
        Offer(Action.CORRECT_CONTENT).takeIf { recognises && !alone && !onlyVideos && picked.count == 1 },
        Offer(Action.HIDE),
        Offer(Action.SHARE).takeIf { isMember && !picked.allShared },
        Offer(Action.UNSHARE, R.string.move_not_contributor.takeIf { picked.anyForeign })
            .takeIf { isMember && picked.anyShared },
    )
}

/** The offer to trim a single video, where the server [trims] any. */
internal fun trimOf(
    picked: Picked,
    trims: Boolean,
): Offer? =
    Offer(Action.TRIM, R.string.trim_not_backed_up.takeIf { picked.onlyOnPhone > 0 })
        .takeIf { trims && picked.count == 1 && picked.videos == 1 }

private val Picked.keepsFromBeingCopied: Int?
    get() =
        when {
            onlyOnPhone > 0 -> R.string.copies_not_backed_up
            count > MOST_COPIES -> R.string.copies_too_many
            else -> null
        }

/** What keeps light and colour from being copied, for which there has to be exactly one photo. */
private val Picked.keepsFromCopying: Int?
    get() =
        when (count - videos) {
            0 -> R.string.colour_only_photos
            1 -> null
            else -> R.string.colour_copy_several
        }

private fun Picked.keepsFromPasting(hasColour: Boolean): Int? =
    when {
        count == videos -> R.string.colour_only_photos
        hasColour -> null
        else -> R.string.colour_paste_none
    }

/** Which of the offers are buttons of a bar, and which are behind the last one of it, in a menu. */
internal data class Arranged(
    val buttons: List<Offer>,
    val menu: List<Offer>,
)

/**
 * Puts [offers] in a bar with room for so many buttons. What does not fit goes into the menu, but never the trash, which
 * is used too often for that.
 */
internal fun arranged(
    offers: List<Offer>,
    room: Int,
): Arranged {
    // Only the menu can say what keeps something from being done.
    val (rare, main) = offers.partition { it.action.onlyInMenu || it.obstacle != null }
    if (rare.isEmpty() && main.size <= room) return Arranged(main, emptyList())
    val left = room - 1
    val trash = main.filter { it.action == Action.TRASH }
    val buttons = if (main.size <= left) main else (main - trash).take(left - trash.size) + trash
    return Arranged(buttons, main - buttons + rare)
}

/** The buttons for [offers] in a bar with [room] for so many. The menu begins with a [choice], which can close it. */
@Composable
internal fun ActionButtons(
    offers: List<Offer>,
    room: Int,
    choice: (@Composable (close: () -> Unit) -> Unit)? = null,
    onAction: (Action) -> Unit,
) {
    val (buttons, menu) = arranged(offers, room)
    buttons.forEach { (action) -> IconAction(action.icon, stringResource(action.label)) { onAction(action) } }
    if (menu.isNotEmpty() || choice != null) MoreActions(menu, choice, onAction)
}

/** Buttons the bar for picked photos has room for on a phone, next to how many there are. */
private const val MOST_BUTTONS = 4

/** The bar for picked photos: how many there are, and what can be done with them. */
@Composable
internal fun SelectionBar(
    picked: Picked,
    offers: List<Offer>,
    labels: Labels,
    onClear: () -> Unit,
    onAction: (Action) -> Unit,
    modifier: Modifier = Modifier,
) {
    FloatingBar(modifier) {
        IconAction(R.drawable.lucide_x, stringResource(R.string.selection_clear), onClick = onClear)
        Count(picked.count, labels, Modifier.weight(1f).padding(horizontal = 4.dp))
        ActionButtons(offers, MOST_BUTTONS, onAction = onAction)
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
    offers: List<Offer>,
    choice: (@Composable (close: () -> Unit) -> Unit)?,
    onAction: (Action) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconAction(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.more_actions)) { open = true }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            choice?.invoke { open = false }
            offers.forEach { offer ->
                OfferItem(offer) {
                    open = false
                    onAction(offer.action)
                }
            }
        }
    }
}

/** An [offer] in a menu; one with an obstacle is off and says why. */
@Composable
internal fun OfferItem(
    offer: Offer,
    onClick: () -> Unit,
) = DropdownMenuItem(
    text = { ItemText(stringResource(offer.action.label), offer.obstacle?.let { stringResource(it) }) },
    enabled = offer.obstacle == null,
    leadingIcon = { EleaIcon(offer.action.icon, null, size = 20.dp) },
    onClick = onClick,
)

/** What an item of a menu says, with the [obstacle] that keeps it from being done. */
@Composable
internal fun ItemText(
    text: String,
    obstacle: String?,
) = Column(Modifier.padding(vertical = 8.dp)) {
    Text(text)
    // Readable, unlike the rest of an item that is off.
    if (obstacle != null) {
        Text(
            obstacle,
            Modifier.widthIn(max = 260.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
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
        title = { Text(labels.count(R.plurals.trash_confirm_title, picked.photos)) },
        text = {
            val where = if (picked.anyShared) R.string.trash_confirm_shared else R.string.trash_confirm_personal
            val stacks = R.string.trash_confirm_stacks.takeIf { picked.photos > picked.count }
            Text(listOfNotNull(stacks, where).map { stringResource(it) }.joinToString(" "))
        },
        confirmButton = { TextButton(onConfirm) { Text(stringResource(R.string.action_trash)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}
