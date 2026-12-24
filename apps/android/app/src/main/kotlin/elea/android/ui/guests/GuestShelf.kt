package elea.android.ui.guests

import elea.android.ui.photos.Selection
import elea.store.GuestBatch
import elea.store.GuestFile
import elea.store.GuestFileState
import elea.store.GuestSummary
import elea.store.Timeline
import elea.store.timeline

/** Files of guests as they are shown: by batch, each under a heading of its own. */
internal class GuestShelf(
    files: List<GuestFile>,
) {
    /** The files of a [batch], which begin at the index [first] among all. */
    class Group(
        val batch: GuestBatch,
        val files: List<GuestFile>,
        val first: Int,
    )

    val groups: List<Group> =
        buildList {
            var first = 0
            for (group in files.groupBy { it.batch.id }.values) {
                add(Group(group.first().batch, group, first))
                first += group.size
            }
        }

    val files: List<GuestFile> = groups.flatMap(Group::files)
    val timeline: Timeline = this.files.timeline()

    private val places = this.files.withIndex().associate { it.value.key to it.index }

    /** Null for what is not here. */
    fun indexOf(key: Any): Int? = places[key]

    /** Which item of the grid the file at [index] is, in which each heading is one as well. */
    fun itemOf(index: Int): Int = index + groups.count { it.first <= index }

    fun picked(selection: Selection): List<GuestFile> = selection.keys.let { keys -> files.filter { it.key in keys } }
}

/** What becomes of [files] that are accepted: the server only takes those it looked into and can read. */
internal class Acceptance(
    files: List<GuestFile>,
) {
    val ready = files.filter { it.state == GuestFileState.READY }
    val checking = files.count { it.state == GuestFileState.CHECKING }
    val unreadable = files.count { it.state == GuestFileState.UNREADABLE }
}

/** Whether there is something to look through, or may be soon. */
internal val GuestSummary.concerns: Boolean get() = enabled || waiting + refused > 0
