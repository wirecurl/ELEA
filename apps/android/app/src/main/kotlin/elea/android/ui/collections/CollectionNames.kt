package elea.android.ui.collections

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceSheet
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
        }

/** What the page of the collections lists together, in this order. */
internal enum class CollectionGroup(
    @StringRes val label: Int,
) {
    FOR_YOU(R.string.collections_for_you),
    MEDIA_TYPES(R.string.collections_media_types),
}

internal val PhotoCollection.group: CollectionGroup
    get() =
        when (this) {
            PhotoCollection.RECENTLY_ADDED,
            PhotoCollection.RECENTLY_EDITED,
            PhotoCollection.TAKEN_BY_ME,
            -> CollectionGroup.FOR_YOU

            PhotoCollection.VIDEOS,
            PhotoCollection.LIVE_PHOTOS,
            PhotoCollection.SELFIES,
            PhotoCollection.PANORAMAS,
            PhotoCollection.BURSTS,
            PhotoCollection.SCREENSHOTS,
            PhotoCollection.RAW,
            -> CollectionGroup.MEDIA_TYPES
        }

/** Asks for a collection, or for none. */
@Composable
internal fun CollectionSheet(
    current: PhotoCollection?,
    onChoose: (PhotoCollection?) -> Unit,
    onDismiss: () -> Unit,
) = ChoiceSheet(
    stringResource(R.string.collection),
    field = null,
    empty = null,
    PhotoCollection.entries.map { Choice(it, stringResource(it.label)) },
    current,
    none = stringResource(R.string.collection_any),
    onChoose,
    onDismiss,
)
