package elea.android.ui.photos.edit

import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import elea.core.BrushStroke
import elea.core.Full
import elea.core.Joining
import elea.core.Mask
import elea.core.MaskKind
import elea.core.ShapeName
import elea.core.Subject
import elea.core.SubjectKind
import elea.core.TintRange
import elea.core.fullForMask
import elea.core.fullForShape
import elea.core.fullForSubject
import elea.core.joinedAs
import elea.core.shapeAt
import elea.core.shapeNames
import elea.core.subjectOf
import elea.core.withFurther
import elea.core.withShape
import elea.core.withoutPart
import elea.engine.Brush
import elea.engine.MaskName
import elea.engine.MaskOutline
import elea.engine.PhotoDraft
import elea.engine.Setting
import elea.engine.dragged
import elea.engine.nameOf
import elea.engine.newMask
import elea.engine.outline
import kotlinx.serialization.Serializable

/** What there is to a mask that a slider changes: where it is, and then what it adds to a [setting] of the photo. */
internal enum class MaskPart(
    val setting: Setting? = null,
) {
    BRIGHTNESS,
    TOLERANCE,
    FEATHER,
    EXPOSURE(Setting.EXPOSURE),
    CONTRAST(Setting.CONTRAST),
    HIGHLIGHTS(Setting.HIGHLIGHTS),
    SHADOWS(Setting.SHADOWS),
    WHITES(Setting.WHITES),
    BLACKS(Setting.BLACKS),
    TEMPERATURE(Setting.TEMPERATURE),
    TINT(Setting.TINT),
    SATURATION(Setting.SATURATION),
    TEXTURE(Setting.TEXTURE),
    CLARITY(Setting.CLARITY),
    DEHAZE(Setting.DEHAZE),
}

/** What an editor does with the masks of its photo: which shape and what of them is chosen, and how the brush paints. */
@Stable
internal class MaskTool(
    private val state: EditorState,
    view: View = View(),
) : StageTool {
    @Serializable
    data class View(
        val index: Int = 0,
        /** Which shape of it: its own, or from 1 on a further one. */
        val shape: Int = 0,
        /** Whether the next stroke begins another mask or shape. */
        val begins: Boolean = false,
        /** What the shape that a stroke begins, or began, does to those before it; null when that is a mask. */
        val joining: Joining? = null,
        /** Whether a finger paints in the chosen one. */
        val paints: Boolean = false,
        val showsArea: Boolean = false,
        val part: MaskPart = MaskPart.EXPOSURE,
        val brush: Brush = Brush(),
    )

    private var view by mutableStateOf(view)
    private val masks get() = state.masks

    /** What is in the way of another mask, of another shape of the chosen one, and of a copy of that. */
    val full: Full? get() = masks.fullForMask()
    val fullOfShapes: Full? get() = mask?.let(masks::fullForShape)
    val fullForCopy: Full? get() = mask?.let { masks.fullForMask(1 + it.parts.size) }

    /** Whether the next stroke begins a mask, as it does again when the first one was undone. */
    val begins: Boolean
        get() =
            full == null &&
                ((view.begins && view.joining == null) || (view.paints && view.index >= masks.size))

    /** How the shape joins the others that the next stroke begins, as it does again when the first one was undone. */
    val joins: Joining?
        get() {
            val mask = masks.getOrNull(view.index) ?: return null
            val isGone = view.paints && view.shape > mask.parts.size
            return view.joining.takeIf { (view.begins || isGone) && masks.fullForShape(mask) == null }
        }

    /** Which mask is chosen, the one after the last while the brush is to begin that; -1 without any. */
    val index: Int get() = if (begins) masks.size else view.index.coerceAtMost(masks.lastIndex)

    /** Null also while it has yet to begin. */
    val mask: Mask? get() = masks.getOrNull(index)

    /** Which of its shapes is chosen, the one after the last while the brush is to begin that. */
    val shape: Int
        get() {
            val last = mask?.parts?.size ?: 0
            return if (joins != null) last + 1 else view.shape.coerceAtMost(last)
        }

    /** That shape as a mask of its own; null also while it has yet to begin. */
    val alone: Mask? get() = mask?.shapeAt(shape)

    /** The chosen mask with the shape that is to begin. */
    private val begun: Mask get() = (mask ?: Mask()).let { mask -> joins?.let { mask.withFurther(Mask(), it) } ?: mask }

    /** What the shapes of the chosen mask are called, also the one that is to begin. */
    val shapeNames: List<ShapeName> get() = if (mask == null) emptyList() else begun.shapeNames

    /** What they are called, also the one that is to begin. */
    val names: List<MaskName>
        get() = (if (begins) masks + Mask() else masks).let { all -> all.indices.map(all::nameOf) }

    val paints: Boolean get() = begins || joins != null || (view.paints && mask != null)
    val brush: Brush get() = view.brush

    val parts: List<MaskPart>
        get() =
            MaskPart.entries.filter {
                when (it) {
                    MaskPart.TOLERANCE -> mask?.color != null
                    MaskPart.FEATHER -> alone?.circle != null
                    else -> true
                }
            }
    val part: MaskPart get() = view.part.takeIf { it in parts } ?: MaskPart.EXPOSURE

    /** Whether the user wants to see where the mask is. */
    val showsArea: Boolean get() = view.showsArea

    /** Whether its controls show. */
    var isOpen by mutableStateOf(false)

    /** The stroke that is being drawn. */
    var stroke: OpenStroke? by mutableStateOf(null)
        private set

    /** Whether its size or how soft it is just changes, which has to be seen on the photo. */
    var isSizing by mutableStateOf(false)
    private var drags by mutableStateOf(false)

    /** Whether where the mask is just changes. */
    val reshapes: Boolean get() = stroke != null || (state.isMoving && (drags || part.setting == null))

    /** What to show as the area of the mask. Under its red no change of light or colour could be seen. */
    val area: MaskArea?
        get() {
            val isSeen = reshapes || (view.showsArea && !state.isMoving)
            if (!isOpen || !isSeen || state.compares) return null
            val stroke = stroke
            val mask = if (stroke == null) mask ?: return null else begun
            return MaskArea(mask, shape, stroke, room)
        }

    /** How many points a further stroke may have. */
    val room: Int by derivedStateOf { if (index < 0) 0 else Brush.roomIn(masks, index, shape) }

    /** The chosen shape in the frame of the crop, in pixels of the photo; null for one of strokes alone. */
    val outline: MaskOutline? by derivedStateOf { alone?.outline() }

    /** The same of the others of its mask. */
    val otherOutlines: List<MaskOutline> by derivedStateOf {
        val mask = mask ?: return@derivedStateOf emptyList()
        (0..mask.parts.size).filter { it != shape }.mapNotNull { mask.shapeAt(it)?.outline() }
    }

    private fun Mask.outline() = state.draft.run { outline(geometry, size.width, size.height) }

    /** The edit with this [mask] in place of the chosen one, or as it is when that was just undone under a slider. */
    fun with(mask: Mask): Step {
        val chosen = index
        return state.now.copy(masks = masks.mapIndexed { index, other -> if (index == chosen) mask else other })
    }

    /** The same with this in place of the chosen [shape][alone]. */
    fun withShape(alone: Mask): Step = mask?.let { with(it.withShape(shape, alone)) } ?: state.now

    /** Goes on with a new mask of a [kind] that has a shape, or with a further shape of the chosen one. */
    fun add(
        kind: MaskKind,
        joining: Joining? = null,
    ) {
        val (width, height) = state.draft.size
        addShape(newMask(kind, state.draft.geometry, width, height), joining)
    }

    private fun addShape(
        new: Mask,
        joining: Joining?,
    ) {
        if (joining == null) return add(new)
        val mask = mask ?: return
        if (fullOfShapes != null) return
        state.change(with(mask.withFurther(new, joining)))
        choose(index, mask.parts.size + 1)
        view = view.copy(showsArea = true)
    }

    /** What is found of this [kind] for a further mask, or if it [joins] for a further shape of the chosen one. */
    fun subjectOf(
        kind: SubjectKind,
        joins: Boolean,
    ): Subject? = masks.subjectOf(kind, mask.takeIf { joins })

    /** What is in the way of such a one. */
    fun fullFor(
        kind: SubjectKind,
        joins: Boolean,
    ): Full? = (if (joins) fullOfShapes else full) ?: masks.fullForSubject(kind, mask.takeIf { joins })

    /** The same of just this [subject]. */
    fun fullFor(
        subject: Subject,
        joins: Boolean,
    ): Full? = (if (joins) fullOfShapes else full) ?: masks.fullForSubject(subject, mask.takeIf { joins })

    val count: Int get() = masks.size

    /**
     * The same with this [subject], or with what [is around][isAround] it. Says what is in the way of that, and else
     * nothing.
     */
    fun addSubject(
        subject: Subject,
        isAround: Boolean,
        joining: Joining? = null,
    ): Full? {
        val full = fullFor(subject, joining != null)
        if (full == null) addShape(Mask(subject = subject, inverted = isAround), joining)
        return full
    }

    private fun add(mask: Mask) {
        if (masks.fullForMask(1 + mask.parts.size) != null) return
        state.change(masks + mask)
        choose(masks.lastIndex, 0)
        view = view.copy(showsArea = true)
    }

    /** Has the next stroke begin a mask, or a further shape of the chosen one. */
    fun beginBrush(joining: Joining? = null) {
        val brush = view.brush.copy(erases = false)
        val index = if (mask == null) view.index else index
        view = view.copy(index = index, begins = true, joining = joining, showsArea = true, brush = brush)
    }

    fun choose(index: Int) {
        if (index != this.index) choose(index, 0)
    }

    fun chooseShape(shape: Int) {
        if (shape != this.shape) choose(index, shape)
    }

    private fun choose(
        index: Int,
        shape: Int,
    ) {
        view = view.copy(index = index, shape = shape, begins = false, joining = null, paints = false)
    }

    fun choose(part: MaskPart) {
        view = view.copy(part = part)
    }

    fun paint(isOn: Boolean) {
        val shape = shape.coerceAtMost(mask?.parts?.size ?: 0)
        view =
            view.copy(shape = shape, begins = false, joining = null, paints = isOn, showsArea = view.showsArea || isOn)
    }

    fun change(brush: Brush) {
        view = view.copy(brush = brush)
    }

    fun showArea(isShown: Boolean) {
        view = view.copy(showsArea = isShown)
    }

    fun invert() {
        mask?.let { state.change(with(it.opposite())) }
    }

    fun invertShape() {
        alone?.let { state.change(withShape(it.copy(inverted = !it.inverted))) }
    }

    /** Has the chosen shape do something else to those before it. */
    fun join(joining: Joining) {
        mask?.let { state.change(with(it.joinedAs(shape, joining))) }
    }

    /** Takes a further shape from its mask. */
    fun deleteShape() {
        val gone = shape
        val mask = mask?.takeIf { gone in 1..it.parts.size } ?: return
        state.change(with(mask.withoutPart(gone)))
        choose(index, gone - 1)
    }

    /** Leaves the mask within its brightness range, or everywhere [but] there. */
    fun leaveRange(but: Boolean) {
        val mask = mask ?: return
        mask.brightness?.let { state.change(with(mask.copy(brightness = it.copy(inverted = but)))) }
    }

    /** Leaves it where the photo has its colour, or everywhere [but] there. */
    fun leaveColour(but: Boolean) {
        val mask = mask ?: return
        mask.color?.let { state.change(with(mask.copy(color = it.copy(inverted = but)))) }
    }

    /** Leaves the mask only where the photo has colours in this [range], or everywhere but there, and shows where that is. */
    fun tint(range: TintRange) {
        val mask = mask ?: return
        state.change(with(mask.copy(color = range.copy(inverted = mask.color?.inverted == true))))
        view = view.copy(part = MaskPart.TOLERANCE, showsArea = true)
    }

    fun untint() {
        val mask = mask ?: return
        state.change(with(mask.copy(color = null)))
        view = view.copy(part = MaskPart.BRIGHTNESS)
    }

    fun duplicate() {
        mask?.let(::add)
    }

    fun delete() {
        val gone = index
        if (mask == null) return
        state.change(masks.filterIndexed { index, _ -> index != gone })
        choose((gone - 1).coerceAtLeast(0), 0)
    }

    override val takesAll: Boolean get() = paints

    override fun strokeAt(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Stroke? {
        if (paints) return if (room > 0) PaintStroke(at, map) else null
        val alone = alone ?: return null
        return shapeOn(map, reach.gap)?.heldAt(at, alone, map, reach)?.let { ShapeStroke(alone, it, map) }
    }

    override fun tap(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Boolean {
        if (!paints) return false
        strokeAt(at, map, reach)?.run {
            begin(at)
            end()
        }
        return true
    }

    /** Where the chosen shape is on the screen, with what turns a circle by a [gap] away from it. */
    fun shapeOn(
        map: StageMap,
        gap: Float,
    ): MaskShape? = outline?.let { MaskShape(it, map, gap) }

    /** Moves what a finger holds of a shape, given [alone], along with it, which is one step of the edit. */
    private inner class ShapeStroke(
        private val alone: Mask,
        private val held: MaskShape.Held,
        private val map: StageMap,
    ) : Stroke {
        private val before = state.trail
        private var from = Offset.Zero

        override fun begin(at: Offset) {
            from = at
            state.begin()
            drags = true
        }

        override fun move(
            to: Offset,
            isSure: Boolean,
        ) {
            // Another finger can undo the mask meanwhile.
            if (state.isMoving) state.show(withShape(alone.dragged(held.grip, map.placeAt(held.at + (to - from)))))
        }

        override fun end() {
            state.end()
            drags = false
        }

        override fun cancel() {
            state.takeBack(before)
            drags = false
        }
    }

    /** Paints along the way of a finger that landed [at] a point. */
    private inner class PaintStroke(
        at: Offset,
        private val map: StageMap,
    ) : Stroke {
        private val brush = this@MaskTool.brush.on(begun, shape)
        private val radius = brush.radiusOn(map.longAt(at))
        private var path = listOf(map.placeAt(at))

        override fun begin(at: Offset) = move(at, isSure = false)

        override fun move(
            to: Offset,
            isSure: Boolean,
        ) {
            val place = map.placeAt(to)
            if (place != path.last()) path = path + place
            stroke = OpenStroke(brush, radius, path, OpenStroke.Finger(to, (radius * map.longAt(to)).toFloat()))
        }

        override fun end() {
            stroke?.within(room)?.let(::keep)
            stroke = null
        }

        override fun cancel() {
            stroke = null
        }

        private fun keep(stroke: BrushStroke) {
            val (index, shape) = index to shape
            val alone = begun.shapeAt(shape) ?: return
            val painted = begun.withShape(shape, alone.copy(strokes = alone.strokes + stroke))
            state.change(masks.take(index) + painted + masks.drop(index + 1))
            view = view.copy(index = index, shape = shape, begins = false, paints = true)
        }
    }

    companion object {
        fun saver(state: EditorState): Saver<MaskTool, String> = viewSaver({ it.view }, { MaskTool(state, it) })
    }
}

/** What of an edit moves the photo about. */
internal val PhotoDraft.geometry: String get() = EDITS.encodeToString(edit)
