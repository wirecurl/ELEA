package elea.android.ui.photos.viewer

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.AnimationVector2D
import androidx.compose.animation.core.VectorConverter
import androidx.compose.animation.core.animate
import androidx.compose.animation.splineBasedDecay
import androidx.compose.foundation.MutatorMutex
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.lerp
import androidx.compose.ui.unit.Density
import elea.android.ui.photos.indexNear
import elea.android.ui.theme.Motion
import elea.store.Timeline

/** What the user frames on the photo: the [face] with a key anew, or without one somebody to add. */
internal data class Framing(
    val face: Long?,
)

/** What the viewer shows and how: which asset, enlarged how far, and whether it is on its way in or out. */
@Stable
internal class ViewerState(
    key: Long? = null,
    private var order: Long = 0,
    controls: Boolean = true,
    entry: Long? = key,
    names: Boolean = false,
    framing: Framing? = null,
    editing: Boolean = false,
    text: Boolean? = null,
    versions: Boolean = false,
) {
    /** The asset shown; null while the viewer is closed. */
    var key: Long? by mutableStateOf(key)
        private set

    /** What stands for it in the timeline: itself or, in a stack, perhaps another photo of that. */
    var entry: Long? by mutableStateOf(entry)
        private set

    /** From 0 in its tile to 1 in the viewer. */
    var opened by mutableFloatStateOf(if (key == null) 0f else 1f)
        private set
    var closing by mutableStateOf(false)
        private set

    /** Whether the bars show, which a tap changes. */
    var controls by mutableStateOf(controls)

    /** Whether the photos say who is who on them. Each opens without that, and those turned to do as it does. */
    var names by mutableStateOf(names)
        private set

    /** The key of the one face that is shown while the others have no [names]. */
    var pointed: Long? by mutableStateOf(null)
        private set

    /**
     * Whether the text in the photos can be read and selected, until the viewer closes. Until somebody asks for it or puts
     * it away it is null, and only the words that were searched for are marked.
     */
    var text: Boolean? by mutableStateOf(text)
        private set

    /** Whether some of the text is selected, which the bars would get in the way of. */
    var selects by mutableStateOf(false)

    var framing by mutableStateOf(framing)
        private set

    /** What there is to say of the photo in full size. */
    var fullSize: FullSize.Note? by mutableStateOf(null)

    /** Whether the photo is open in the editor. */
    var editing by mutableStateOf(editing)
        private set

    /** Whether the versions of the photo are there to look through. */
    var versions by mutableStateOf(versions)
        private set

    /** The videos that play from their original, as the user chose, until the viewer closes. */
    private var originals = emptySet<Long>()

    /** How much of the bottom the bars take, in pixels. */
    var barsHeight by mutableIntStateOf(0)
    var zoom by mutableStateOf(Zoom())
        private set
    var pull by mutableStateOf(Pull())
        private set

    /** The room for the photo, and the photo's width over its height. */
    var room by mutableStateOf(Size.Zero)
    var aspect by mutableFloatStateOf(1f)
    private val edited get() = Frame(room.width, room.height, aspect)
    private val frame get() = instead?.let { edited.copy(aspect = it.aspect) } ?: edited

    /** What shows in place of the photo, which [zoom] is of then. */
    private var instead: Instead? by mutableStateOf(null)

    /** What was shown of the photo before what is there [instead], and what of that. */
    private var before: Pair<Zoom, Zoom>? = null

    /** Whether it has come out of its tile. */
    val isOpen: Boolean by derivedStateOf { opened == 1f }

    /** Whether something is done to the photo that nothing else may get in the way of. */
    private val isBusy: Boolean get() = this.framing != null || this.editing

    /** Whether there is room for what floats over the photo. */
    private val isClear: Boolean get() = opened > 0f && !closing && pull.share == 0f && !isBusy

    val showsBars: Boolean by derivedStateOf { this.controls && isClear && !selects }

    val showsFaces: Boolean by derivedStateOf {
        showsBars && isOpen && !this.versions && (this.names || pointed != null)
    }

    val showsText: Boolean by derivedStateOf { isOpen && isClear && !this.versions && this.text == true }

    /** Whether the words that were searched for are marked. */
    val showsFound: Boolean by derivedStateOf {
        isOpen && showsBars && !this.versions && this.text == null && !showsFaces
    }

    /** At rest, when a swipe goes on to the next photo. */
    val turns: Boolean by derivedStateOf { isOpen && !closing && zoom.isFit && pull == Pull() && !isBusy }

    /** Only one thing moves the photo at a time, the last one that wants to. */
    private val moves = MutatorMutex()

    /**
     * Where the photo is drawn in its page. On its way or pulled it is drawn at its smallest, all of it, and the page is moved
     * and enlarged: a page draws nothing beyond its own edges.
     */
    fun place(): Rect = frame.place(if (isOpen && !closing && pull == Pull()) zoom else Zoom())

    /**
     * Puts [another] picture of the photo in the place of the one shown, or with null that again. It shows the same part
     * as large. What is done to a photo is done to the one shown.
     */
    fun compare(another: Instead?) {
        val next = another.takeUnless { isBusy }
        val last = instead
        if (next == last) return
        if (next is OtherEdit && last is OtherEdit && next.to == last.to) {
            // The photo now shows as what was only looked at, so nothing moves.
            before = null
            instead = next
            return
        }
        last?.let {
            val (edited, taken) = before ?: (Zoom() to null)
            // The way there and back may lose some at the edges and limits.
            zoom = if (zoom == taken) edited else it.zoomTo(this.edited, zoom)
        }
        before = next?.zoomFrom(edited, zoom)?.let { zoom to it }
        before?.let { (_, taken) -> zoom = taken }
        instead = next
    }

    /** How many pixels wide the photo is on the screen, with what is beyond the edges. */
    val width: Float get() = frame.fitted.width * zoom.scale

    /** Where the photo is on the screen: on its way out of its [tile] or, without one, where it goes. */
    fun box(tile: Rect?): Rect {
        val rest = pull.move(frame.place(zoom), room)
        return if (tile == null) rest else lerp(tile, rest, opened)
    }

    /** Takes the asset at [index] out of its tile. */
    suspend fun open(
        timeline: Timeline,
        index: Int,
    ) {
        stand(timeline, index)
        controls = true
        names = false
        text = null
        zoom = Zoom()
        pull = Pull()
        opened = 0f
        moves.mutate {
            animate(0f, 1f, animationSpec = Motion.page()) { value, _ -> opened = value }
        }
    }

    /** Shows the asset at [index] at once, as if it had been open. */
    fun show(
        timeline: Timeline,
        index: Int,
    ) {
        stand(timeline, index)
        controls = true
        names = false
        text = null
        zoom = Zoom()
        pull = Pull()
        opened = 1f
    }

    suspend fun close() {
        if (key == null || closing) return
        leave()
        closing = true
        moves.mutate {
            animate(opened, 0f, animationSpec = Motion.page()) { value, _ -> opened = value }
        }
        key = null
        entry = null
        originals = emptySet()
        closing = false
    }

    fun playsOriginal(video: Long): Boolean = video in originals

    /** Notes whether the video shown plays from its original. */
    fun keepOriginal(wanted: Boolean) {
        key?.let { originals = if (wanted) originals + it else originals - it }
    }

    /** Finds what stands for the asset in [timeline], or what is now in its place; null when there is nothing. */
    fun indexIn(timeline: Timeline): Int? = entry?.let { timeline.indexNear(it, order) }

    /** Shows the asset at [index]. */
    fun turnTo(
        timeline: Timeline,
        index: Int,
    ) {
        if (key == null || timeline.key(index) == entry) return
        stand(timeline, index)
        zoom = Zoom()
    }

    private fun stand(
        timeline: Timeline,
        index: Int,
    ) {
        key = timeline.key(index)
        entry = key
        order = timeline.order(index)
        leave()
    }

    /** Ends what was about the photo before. */
    private fun leave() {
        pointed = null
        framing = null
        editing = false
        versions = false
    }

    /** Shows who is who, or no longer. */
    fun toggleNames() {
        names = !names && pointed == null
        pointed = null
        if (names) putTextAway()
    }

    /** Shows the text to read and select, or no longer. */
    fun toggleText() {
        text = text != true
        names = false
        pointed = null
    }

    /** Both on the photo would lie on top of each other. */
    private fun putTextAway() {
        if (text == true) text = false
    }

    /** Shows where the face with this key is. */
    fun point(face: Long) {
        controls = true
        pointed = face
        putTextAway()
    }

    /** Has the user frame somebody to add or, with its key, a [face] anew. */
    fun frame(face: Long?) {
        framing = Framing(face)
    }

    fun endFraming() {
        framing = null
    }

    /** Opens the photo in the editor. */
    fun edit() {
        editing = true
    }

    fun endEditing() {
        editing = false
    }

    /** Shows what the photo can show, to look through that. */
    fun lookThroughVersions() {
        controls = true
        versions = true
    }

    fun endVersions() {
        versions = false
    }

    /** Shows the photo with this [key] of the same stack. */
    fun turnWithin(key: Long) {
        if (this.key == null || this.key == key) return
        this.key = key
        leave()
        zoom = Zoom()
    }

    /** Stays with the photo, which has the key [same] in the [timeline] that is about to show, where [entry] stands for it. */
    fun follow(
        timeline: Timeline,
        same: Long,
        entry: Long,
    ) {
        key = same
        this.entry = entry
        val index = timeline.indexOf(entry)
        if (index >= 0) order = timeline.order(index)
    }

    /** Stops what moves on its own, since a finger is on it. */
    suspend fun hold() = moves.mutate {}

    fun pinch(
        centre: Offset,
        distance: Offset,
        factor: Float,
    ) {
        zoom = frame.pan(frame.zoomAt(zoom, factor, centre), distance)
    }

    suspend fun toggleZoom(point: Offset) =
        moves.mutate {
            val from = frame.place(zoom)
            val target = frame.toggle(zoom, point)
            val to = frame.place(target)
            // Between two places on the screen, which is a zoom around one point; between two scales it is not.
            animate(0f, 1f, animationSpec = Motion.control()) { value, _ ->
                zoom = frame.zoomOf(lerp(from, to, value))
            }
            // Another picture may have come in between, which has another shape.
            zoom = frame.clamp(target)
        }

    /** Lets an enlarged photo slide on at [velocity]. */
    suspend fun fling(
        velocity: Offset,
        density: Density,
    ) = moves.mutate {
        var last = Offset.Zero
        Animatable<Offset, AnimationVector2D>(last, Offset.VectorConverter)
            .animateDecay(velocity, splineBasedDecay(density)) {
                zoom = frame.pan(zoom, value - last)
                last = value
            }
    }

    fun pullTo(pull: Pull) {
        if (!closing) this.pull = pull
    }

    /** Lets the photo go back to its place. */
    suspend fun release() =
        moves.mutate {
            val from = pull
            animate(1f, 0f, animationSpec = Motion.control()) { value, _ ->
                pull = Pull(from.offset * value, from.share * value)
            }
            // An offset of -0.0 is not equal to none.
            pull = Pull()
        }

    companion object {
        val Saver: Saver<ViewerState, Any> =
            listSaver(
                save = { state ->
                    val (key, entry) = if (state.closing) null to null else state.key to state.entry
                    val framing = state.framing
                    val framed = listOf(framing != null, framing?.face)
                    listOf(key, state.order, state.controls, entry, state.names) + framed + state.editing + state.text +
                        state.versions
                },
                restore = {
                    ViewerState(
                        key = it[0] as Long?,
                        order = it[1] as Long,
                        controls = it[2] as Boolean,
                        entry = it[3] as Long?,
                        names = it[4] as Boolean,
                        framing = if (it[5] as Boolean) Framing(it[6] as Long?) else null,
                        editing = it[7] as Boolean,
                        text = it[8] as Boolean?,
                        versions = it[9] as Boolean,
                    )
                },
            )
    }
}
