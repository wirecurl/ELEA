package elea.android.ui.photos.versions

import elea.engine.isSameState
import elea.store.PhotoState

/** Whether a photo shows the same in two states, each as [PhotoState.text], and by the same style. */
internal fun isAlike(
    one: String,
    other: String,
): Boolean =
    try {
        isSameState(one, other)
    } catch (_: RuntimeException) {
        // One of them has settings in a form only a later app reads, so it is no state this one has the like of.
        false
    }
