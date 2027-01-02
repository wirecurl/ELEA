package elea.android.ui.photos.edit

import android.graphics.Bitmap
import androidx.annotation.StringRes
import elea.android.R
import elea.engine.Level
import elea.engine.PhotoDraft
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** What came of levelling a photo by its lines, and what is said of it. */
internal enum class Levelling(
    @StringRes val text: Int?,
) {
    /** The photo shows it. */
    CHANGED(null),
    LEVEL(R.string.edit_automatic_level),
    UNCLEAR(R.string.edit_automatic_unclear),
}

/** Straightens and, where [tilts], tilts the photo in one step, by what [find] says of a draft of it. */
internal suspend fun EditorState.level(
    tilts: Boolean,
    find: suspend (PhotoDraft) -> Level?,
): Levelling {
    var asked: PhotoDraft
    var found: Level?
    do {
        asked = draft
        found = find(asked)
        // It may have been turned meanwhile.
    } while (draft.mirrored != asked.mirrored || draft.quarterTurns != asked.quarterTurns)
    val level = found?.let { draft.levelled(it.straighten, if (tilts) it.tilt else draft.tilt) }
    return when {
        level == null -> {
            Levelling.UNCLEAR
        }

        level.edit.isLike(draft.edit) -> {
            Levelling.LEVEL
        }

        else -> {
            change(level)
            Levelling.CHANGED
        }
    }
}

/** What the lines in this picture of a photo say of a [draft] of it. */
internal suspend fun Bitmap.levelOf(draft: PhotoDraft): Level? =
    withContext(Dispatchers.Default) { Level.of(toPixels(), draft.mirrored, draft.quarterTurns) }
