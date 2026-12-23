package elea.android.ui.photos

import android.content.res.Resources
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import elea.android.R
import elea.store.Change
import elea.store.Library
import elea.store.Timeline

/** What a move does to photos. */
internal class Move(
    /** Those that are not there already. */
    val keys: LongArray,
    /** Whether the user can take it back, which only who added a photo can once it is shared. */
    val canUndo: Boolean,
)

/** What becomes of the photos of [timeline] with the [keys] when [change] moves them. */
internal fun moveOf(
    timeline: Timeline,
    keys: Set<Long>,
    change: Change,
): Move {
    val moved =
        (0 until timeline.size).filter {
            timeline.key(it) in keys && timeline.isShared(it) == (change == Change.UNSHARE)
        }
    return Move(
        LongArray(moved.size) { timeline.key(moved[it]) },
        canUndo = change == Change.UNSHARE || moved.none(timeline::isForeign),
    )
}

/** Moves photos to the other library, says so in [messages], and takes it back if the user wants that. */
internal suspend fun Library.move(
    move: Move,
    change: Change,
    messages: SnackbarHostState,
    resources: Resources,
    labels: Labels,
) {
    // When it cannot be, whoever collects the refusals says why.
    if (!change(change, move.keys)) return
    val text = if (change == Change.SHARE) R.plurals.move_done_shared else R.plurals.move_done_personal
    val answer =
        messages.showSnackbar(
            labels.count(text, move.keys.size),
            actionLabel = if (move.canUndo) resources.getString(R.string.undo) else null,
            duration = SnackbarDuration.Long,
        )
    if (answer == SnackbarResult.ActionPerformed) {
        change(if (change == Change.SHARE) Change.UNSHARE else Change.SHARE, move.keys)
    }
}
