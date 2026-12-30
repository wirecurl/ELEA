package elea.android.ui.photos.versions

import elea.android.ui.photos.edit.PhotoEdits
import elea.store.Asset
import elea.store.PhotoState
import elea.store.PhotoVersion

/** The versions of a photo that is open in the editor, and what that does with them. */
internal class KeptVersions(
    asset: Asset,
    private val edits: PhotoEdits,
) {
    private val key = asset.key
    val all: List<PhotoVersion> = asset.versions

    /** What the photo shows until the edit is saved. */
    val before: PhotoState = asset.edit?.photoState ?: PhotoState.ORIGINAL

    fun keep(
        name: String,
        state: PhotoState,
    ) = edits.keep(key, name, state)

    fun drop(version: PhotoVersion) = edits.drop(key, version.name, version.state)
}
