package elea.android.ui.photos.edit

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.Offset
import elea.core.MOST_EYES
import elea.core.Place
import elea.core.RedEye
import elea.engine.EyeFound
import elea.engine.EyeSearch
import elea.engine.areEyes
import kotlinx.coroutines.flow.collectLatest
import kotlinx.serialization.Serializable
import kotlin.math.hypot
import kotlin.math.max

/** Where pupils are looked for. */
internal interface EyePictures {
    /** The longer side of the preview. */
    val side: Int

    suspend fun inPreview(search: EyeSearch): EyeFound

    /** Null when the file cannot be had. */
    suspend fun inFile(search: EyeSearch): EyeFound?
}

/** What there is to say about what was done last. */
internal enum class EyeNotice {
    /** No red pupil is there. */
    NONE,

    /** The photo takes no more. */
    FULL,
}

/** A place where a pupil is being looked for. */
@Serializable
internal data class AwaitedEye(
    val number: Int,
    val search: EyeSearch,
    /** The eye that is moved there; without one it becomes another. */
    val replaces: RedEye? = null,
    /** What the preview has there, while the file is to tell. */
    val rough: RedEye? = null,
)

/**
 * What an editor does with the red eyes of its photo, as `crates/editing` does for the desktop app (`eye_tool.rs`): a
 * pupil is looked for where a finger taps, and only then is it part of the edit, each change as one step.
 */
@Stable
internal class EyeTool(
    private val state: EditorState,
    start: View = View(),
) : StageTool {
    @Serializable
    data class View(
        val isOn: Boolean = false,
        val index: Int = NOBODY,
        val showsMarks: Boolean = true,
        val awaited: List<AwaitedEye> = emptyList(),
        /** How many were awaited so far. */
        val count: Int = 0,
        val notice: EyeNotice? = null,
    )

    private var view by mutableStateOf(start)
    private val eyes get() = state.eyes

    /** Whether fingers correct eyes, not spots. */
    val isOn: Boolean get() = view.isOn

    val hasEyes: Boolean get() = eyes.isNotEmpty()

    /** Which eye is chosen; -1 without one. */
    val index: Int get() = if (view.index in eyes.indices) view.index else NOBODY

    val notice: EyeNotice? get() = view.notice.takeIf { spoken === state.trail }

    /** What was done when something was said last; it is no longer so once more is done or undone. */
    private var spoken by mutableStateOf(state.trail)

    /** Whether something is being looked for that is to be part of the edit. */
    val isSearching: Boolean get() = view.awaited.isNotEmpty()

    /** Whether that takes the photo in full size. */
    val needsFile: Boolean get() = view.awaited.firstOrNull()?.run { search.unsure > 0 } == true

    /** Whether nothing is to be seen but the photo. */
    var isFull by mutableStateOf(false)

    /** Whether marks show, by which alone an eye can be taken hold of. */
    val hasMarks: Boolean get() = view.showsMarks && !isFull

    /** Where the finger is that drags an eye, which one, and where in the photo it has it. */
    var finger: Offset? by mutableStateOf(null)
        private set
    var moved: Pair<RedEye, Place>? by mutableStateOf(null)
        private set

    /** Where pupils are being looked for. */
    val awaited: List<Place> get() = view.awaited.map { it.search.at }

    /** Whether something else is being looked for in place of an [eye]. */
    fun isLeaving(eye: RedEye): Boolean = view.awaited.any { it.replaces == eye }

    fun turn(isOn: Boolean) {
        view = view.copy(isOn = isOn)
    }

    fun showMarks(isShown: Boolean) {
        view = view.copy(showsMarks = isShown)
    }

    fun choose(index: Int) {
        say(null)
        view = view.copy(index = index)
    }

    /** Leaves an eye as red as it was. */
    fun delete(index: Int = this.index) {
        val gone = eyes.getOrNull(index) ?: return
        view = view.copy(index = NOBODY, awaited = view.awaited.filter { it.replaces != gone })
        state.darken(eyes.filterIndexed { other, _ -> other != index })
        say(null)
    }

    /** Takes back what was tapped last while it is being looked for. Says whether there was something. */
    fun dropLast(): Boolean {
        if (!isSearching) return false
        view = view.copy(awaited = view.awaited.dropLast(1), notice = null)
        return true
    }

    private fun say(notice: EyeNotice?) {
        spoken = state.trail
        view = view.copy(notice = notice)
    }

    private fun await(
        search: EyeSearch,
        replaces: RedEye? = null,
    ) {
        say(null)
        val others = view.awaited.filter { it.replaces == null || it.replaces != replaces }
        val next = AwaitedEye(view.count + 1, search, replaces)
        view = view.copy(awaited = others + next, count = next.number)
    }

    private fun add(search: EyeSearch) {
        val news = view.awaited.filter { it.replaces == null }
        // The second tap of a double one.
        if (news.any { it.search.at.farFrom(search.at) < search.reach }) return
        if (eyes.size + news.size >= MOST_EYES) return say(EyeNotice.FULL)
        view = view.copy(index = NOBODY)
        await(search)
    }

    /** Looks for pupils in the [pictures] of the photo, until it is cancelled. */
    suspend fun search(pictures: EyePictures) =
        snapshotFlow { view.awaited.firstOrNull() }.collectLatest { task ->
            if (task == null) return@collectLatest
            val isInFile = task.search.unsure > 0
            val found = task.search.run { if (isInFile) pictures.inFile(this) else pictures.inPreview(this) }
            if (found == null || found.isSure || isInFile) {
                take(task, if (found == null) task.rough else found.eye)
            } else {
                val further = task.copy(search = task.search.copy(unsure = pictures.side), rough = found.eye)
                view = view.copy(awaited = view.awaited.map { if (it == task) further else it })
            }
        }

    private fun take(
        awaited: AwaitedEye,
        eye: RedEye?,
    ) {
        view = view.copy(awaited = view.awaited - awaited)
        val index = awaited.replaces?.let(eyes::indexOf) ?: eyes.size
        // An undo may have taken it away.
        if (index < 0) return
        if (eye == null) return say(EyeNotice.NONE)
        val known =
            eyes.indices.find { it != index && eyes[it].at.farFrom(eye.at) < max(eyes[it].radius, eye.radius) / 2 }
        // No pupil is ever darkened twice.
        if (known != null) return choose(known)
        val next = eyes.take(index) + eye + eyes.drop(index + 1)
        if (!state.draft.size.run { next.areEyes(width, height) }) return say(EyeNotice.FULL)
        state.darken(next)
        choose(index)
    }

    override val takesAll get() = true

    /** Which eye a finger [at] a point of the screen takes hold of: the closest there is. */
    private fun eyeAt(
        at: Offset,
        map: StageMap,
        near: Float,
    ): Int? {
        if (!hasMarks) return null

        fun offRing(eye: RedEye): Float {
            val middle = map.pointOf(eye.at)
            val ring = max((eye.radius * map.longAt(middle)).toFloat(), near / 2) + near / 2
            return if (middle in map && !isLeaving(eye)) (middle - at).getDistance() - ring else Float.MAX_VALUE
        }
        return eyes.indices.minByOrNull { offRing(eyes[it]) }?.takeIf { offRing(eyes[it]) <= 0 }
    }

    private fun searchAt(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): EyeSearch {
        val (width, height) = state.draft.size
        val long = max(width, height).toDouble()
        val place = map.placeAt(at)
        val inPhoto = Place(place.x.coerceIn(0.0, width / long), place.y.coerceIn(0.0, height / long))
        return EyeSearch(inPhoto, reach.line / map.longAt(at))
    }

    override fun strokeAt(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Stroke? = eyeAt(at, map, reach.line)?.let { EyeStroke(it, at, map, reach) }

    override fun tap(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Boolean {
        val index = eyeAt(at, map, reach.line)
        when {
            index != null -> choose(index)
            at in map -> add(searchAt(at, map, reach))
            else -> return false
        }
        return true
    }

    /** Drags an eye to where another pupil is, which is looked for there. */
    private inner class EyeStroke(
        private val index: Int,
        private val from: Offset,
        private val map: StageMap,
        private val reach: MaskReach,
    ) : Stroke {
        private val eye = eyes[index]
        private val middle = map.pointOf(eye.at)

        override fun begin(at: Offset) = choose(index)

        override fun move(
            to: Offset,
            isSure: Boolean,
        ) {
            finger = to
            moved = eye to searchAt(middle + to - from, map, reach).at
        }

        override fun end() {
            val to = finger
            cancel()
            // Another finger can undo it meanwhile.
            if (to != null && eye in eyes) await(searchAt(middle + to - from, map, reach), eye)
        }

        override fun cancel() {
            finger = null
            moved = null
        }
    }

    companion object {
        const val NOBODY = -1

        fun saver(state: EditorState): Saver<EyeTool, String> = viewSaver({ it.view }, { EyeTool(state, it) })
    }
}

private fun Place.farFrom(other: Place) = hypot(x - other.x, y - other.y)
