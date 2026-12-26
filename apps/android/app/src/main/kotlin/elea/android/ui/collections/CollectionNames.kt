package elea.android.ui.collections

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceSheet
import elea.store.CollectionSummary
import elea.store.PhotoCollection

@get:StringRes
internal val PhotoCollection.label: Int
    get() =
        when (this) {
            PhotoCollection.RECENTLY_ADDED -> R.string.collection_recently_added
            PhotoCollection.RECENTLY_EDITED -> R.string.collection_recently_edited
            PhotoCollection.TAKEN_BY_ME -> R.string.collection_taken_by_me
            PhotoCollection.VIDEOS -> R.string.collection_videos
            PhotoCollection.LIVE_PHOTOS -> R.string.collection_live_photos
            PhotoCollection.SELFIES -> R.string.collection_selfies
            PhotoCollection.PANORAMAS -> R.string.collection_panoramas
            PhotoCollection.BURSTS -> R.string.collection_bursts
            PhotoCollection.SCREENSHOTS -> R.string.collection_screenshots
            PhotoCollection.RAW -> R.string.collection_raw
            PhotoCollection.DOCUMENTS -> R.string.collection_documents
            PhotoCollection.RECEIPTS -> R.string.collection_receipts
            PhotoCollection.HANDWRITING -> R.string.collection_handwriting
            PhotoCollection.ILLUSTRATIONS -> R.string.collection_illustrations
            PhotoCollection.QR_CODES -> R.string.collection_qr_codes
        }

/** What the page of the collections lists together, in this order. */
internal enum class CollectionGroup(
    @StringRes val label: Int,
) {
    FOR_YOU(R.string.collections_for_you),

    /** What the server finds by looking at the photos. */
    CONTENT(R.string.collections_content),
    MEDIA_TYPES(R.string.collections_media_types),
}

internal val PhotoCollection.group: CollectionGroup
    get() =
        when (this) {
            PhotoCollection.RECENTLY_ADDED,
            PhotoCollection.RECENTLY_EDITED,
            PhotoCollection.TAKEN_BY_ME,
            -> CollectionGroup.FOR_YOU

            PhotoCollection.DOCUMENTS,
            PhotoCollection.RECEIPTS,
            PhotoCollection.HANDWRITING,
            PhotoCollection.ILLUSTRATIONS,
            PhotoCollection.QR_CODES,
            -> CollectionGroup.CONTENT

            PhotoCollection.VIDEOS,
            PhotoCollection.LIVE_PHOTOS,
            PhotoCollection.SELFIES,
            PhotoCollection.PANORAMAS,
            PhotoCollection.BURSTS,
            PhotoCollection.SCREENSHOTS,
            PhotoCollection.RAW,
            -> CollectionGroup.MEDIA_TYPES
        }

/** The collections with their groups, which are left out when empty; not so that of the contents while it [mayGrow]. */
internal fun inGroups(
    collections: List<CollectionSummary>,
    mayGrow: Boolean,
): List<Pair<CollectionGroup, List<CollectionSummary>>> =
    CollectionGroup.entries
        .map { group -> group to collections.filter { it.collection.group == group } }
        .filter { (group, its) -> its.isNotEmpty() || (mayGrow && group == CollectionGroup.CONTENT) }

/** Asks for a collection, or for none. Those that a server has to recognise are there if it [recognises] any. */
@Composable
internal fun CollectionSheet(
    recognises: Boolean,
    current: PhotoCollection?,
    onChoose: (PhotoCollection?) -> Unit,
    onDismiss: () -> Unit,
) = ChoiceSheet(
    stringResource(R.string.collection),
    field = null,
    empty = null,
    PhotoCollection.entries
        .filter {
            recognises || !it.isRecognised || it == current
        }.map { Choice(it, stringResource(it.label)) },
    current,
    none = stringResource(R.string.collection_any),
    onChoose,
    onDismiss,
)
