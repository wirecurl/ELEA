package elea.android.ui.photos.edit

import androidx.compose.animation.core.animate
import androidx.compose.foundation.MutatorMutex
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.util.lerp
import elea.android.ui.theme.Motion
import elea.core.Area
import elea.core.CropBox
import elea.core.CropGrip
import elea.core.CropRatio
import elea.core.PhotoDraft
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.engine.Colour
import java.io.ByteArrayOutputStream
import java.util.zip.DeflaterOutputStream
import java.util.zip.InflaterInputStream
import kotlin.math.min

/** Steps that can be undone in the editor. */
private const val MOST_STEPS = 50

/** Where the pixels of the turned photo are on the screen. */
internal data class Placement(
    val scale: Float,
    val origin: Offset,
) {
    fun rectOf(crop: CropBox): Rect =
        Rect(
            Offset(crop.left.toFloat(), crop.top.toFloat()) * scale + origin,
            Size(crop.width.toFloat(), crop.height.toFloat()) * scale,
        )

    companion object {
        /** Has [crop] fill the [room] as far as its shape allows, from its middle. */
        fun of(
            crop: CropBox,
            room: Rect,
        ): Placement {
            val scale = min(room.width / crop.width, room.height / crop.height).toFloat()
            return Placement(scale, room.center - Offset(crop.centreX.toFloat(), crop.centreY.toFloat()) * scale)
        }

        fun between(
            from: Placement,
            to: Placement,
            part: Float,
        ) = Placement(
            lerp(from.scale, to.scale, part),
            Offset(lerp(from.origin.x, to.origin.x, part), lerp(from.origin.y, to.origin.y, part)),
        )
    }
}

/** How the photo differs on the screen from where it comes to rest. */
internal data class Swing(
    val degrees: Float = 0f,
    val scaleX: Float = 1f,
    val scale: Float = 1f,
) {
    /** What is left of it after a [part] of the way. */
    fun after(part: Float) = Swing(lerp(degrees, 0f, part), lerp(scaleX, 1f, part), lerp(scale, 1f, part))
}

/** An edit on its way: how the photo is turned and cropped, and its light and colour. */
internal data class Step(
    val draft: PhotoDraft,
    val colour: Colour = Colour.PLAIN,
)

/** The edit a user makes of a photo: as it was at the [start], as it is [now], and the steps in between. */
@Stable
internal class EditorState(
    val start: Step,
    now: Step = start,
    private var past: List<Step> = emptyList(),
    private var future: List<Step> = emptyList(),
) {
    private var now by mutableStateOf(now)
    val draft: PhotoDraft get() = now.draft
    val colour: Colour get() = now.colour
    var canUndo by mutableStateOf(past.isNotEmpty())
        private set
    var canRedo by mutableStateOf(future.isNotEmpty())
        private set

    /** Whether the photo shows without the edit, or without its light and colour where those are changed. */
    var compares by mutableStateOf(false)

    /** The room the crop is shown in. */
    var room by mutableStateOf(Rect.Zero)

    var swing by mutableStateOf(Swing())
        private set

    /** Where the photo stays while a side of the crop is dragged over it, and what it settles from afterwards. */
    private var held: Placement? by mutableStateOf(null)
    private var settled by mutableFloatStateOf(0f)

    /** What a gesture began with. */
    private var before: Step? = null

    /** Only one thing moves the photo at a time, the last one that wants to. */
    private val moves = MutatorMutex()

    val isChanged: Boolean get() = !draft.edit.isLike(start.draft.edit) || colour != start.colour

    val isOriginal: Boolean get() = draft.edit.isLike(PhotoEdit.NONE) && isPlain

    /** Whether light and colour are those of the file. */
    val isPlain: Boolean get() = colour == Colour.PLAIN

    val placement: Placement
        get() {
            val rest = Placement.of(draft.crop, room)
            return held?.let { Placement.between(it, rest, settled) } ?: rest
        }

    /** Begins what counts as one step, however long it takes, until [end]. */
    fun begin() {
        if (before == null) before = now
    }

    fun show(draft: PhotoDraft) {
        now = now.copy(draft = draft)
    }

    fun show(colour: Colour) {
        now = now.copy(colour = colour)
    }

    fun end() {
        val from = before ?: return
        before = null
        if (from != now) record(from)
    }

    private fun record(from: Step) {
        past = (past + from).takeLast(MOST_STEPS)
        future = emptyList()
        tell()
    }

    private fun tell() {
        canUndo = past.isNotEmpty()
        canRedo = future.isNotEmpty()
    }

    /** Goes on to [draft] in one step. */
    fun change(draft: PhotoDraft) = change(now.copy(draft = draft))

    /** Goes on to [colour] in one step. */
    fun change(colour: Colour) = change(now.copy(colour = colour))

    private fun change(to: Step) {
        end()
        begin()
        now = to
        end()
    }

    fun undo() {
        end()
        val to = past.lastOrNull() ?: return
        past = past.dropLast(1)
        future = future + now
        now = to
        tell()
    }

    fun redo() {
        end()
        val to = future.lastOrNull() ?: return
        future = future.dropLast(1)
        past = past + now
        now = to
        tell()
    }

    /** Back to the photo as its file is. */
    fun reset() = change(Step(PhotoDraft(draft.size)))

    /** Turns the photo clockwise by [quarters], 1 or -1, which shows as a motion. */
    suspend fun turn(quarters: Int) {
        val scale = Placement.of(draft.crop, room).scale
        change(draft.turned(quarters))
        swing(Swing(degrees = -90f * quarters, scale = scale / Placement.of(draft.crop, room).scale))
    }

    suspend fun mirror() {
        change(draft.flipped())
        swing(Swing(scaleX = -1f))
    }

    private suspend fun swing(from: Swing) {
        swing = from
        moves.mutate {
            held = null
            try {
                animate(0f, 1f, animationSpec = Motion.control()) { value, _ -> swing = from.after(value) }
            } finally {
                swing = Swing()
            }
        }
    }

    /** Has the photo stay where it is while its crop changes. */
    fun hold() {
        held = placement
        settled = 0f
    }

    /** Lets the crop go back into the middle, as large as there is room for. */
    suspend fun settle() {
        val from = held ?: return
        moves.mutate {
            animate(0f, 1f, animationSpec = Motion.control()) { value, _ -> if (held === from) settled = value }
            if (held === from) held = null
        }
    }

    companion object {
        /** Numbers of a draft in [Saver]. */
        private const val NUMBERS = 11

        val Saver: Saver<EditorState, Any> =
            listSaver(
                save = { state ->
                    val steps = listOf(state.start, state.now) + state.past + state.future
                    listOf(
                        state.past.size,
                        steps.flatMap { it.draft.numbers() }.toDoubleArray(),
                        packed(steps.map { it.colour.text }),
                    )
                },
                restore = { (past, numbers, colours) ->
                    val drafts = (numbers as DoubleArray).toList().chunked(NUMBERS).map(::draftOf)
                    val steps =
                        drafts.zip(unpacked(colours as ByteArray)) { draft, text -> Step(draft, Colour.of(text)) }
                    val others = steps.drop(2)
                    EditorState(steps[0], steps[1], others.take(past as Int), others.drop(past))
                },
            )

        /** Android ends an app that asks it to keep a megabyte, and what the steps are made of is much the same. */
        private fun packed(texts: List<String>): ByteArray =
            ByteArrayOutputStream()
                .also { bytes ->
                    DeflaterOutputStream(bytes).bufferedWriter().use { it.write(texts.joinToString("\n")) }
                }.toByteArray()

        private fun unpacked(bytes: ByteArray): List<String> =
            InflaterInputStream(bytes.inputStream()).bufferedReader().use { it.readText() }.split("\n")

        private fun PhotoDraft.numbers(): List<Double> =
            listOf(size.width, size.height, if (mirrored) 1 else 0, quarterTurns, ratio.ordinal, if (upright) 1 else 0)
                .map(Int::toDouble) + listOf(straighten, area.left, area.top, area.width, area.height)

        private fun draftOf(numbers: List<Double>): PhotoDraft {
            val (width, height, mirrored, quarterTurns, ratio) = numbers.map(Double::toInt)
            return PhotoDraft(
                PhotoSize(width, height),
                mirrored == 1,
                quarterTurns,
                straighten = numbers[6],
                Area(numbers[7], numbers[8], numbers[9], numbers[10]),
                CropRatio.entries[ratio],
                upright = numbers[5] == 1.0,
            )
        }
    }
}

/**
 * The side or corner of a crop at [box] that a finger at [point] takes hold of from up to [reach] away. The middle third
 * of a narrow crop is left for moving it.
 */
internal fun gripAt(
    point: Offset,
    box: Rect,
    reach: Float,
): CropGrip? {
    fun side(
        at: Float,
        from: Float,
        to: Float,
    ): Int? {
        val inside = min(reach, (to - from) / 3)
        return when {
            at < from - reach || at > to + reach -> null
            at < from + inside -> -1
            at > to - inside -> 1
            else -> 0
        }
    }
    val across = side(point.x, box.left, box.right) ?: return null
    val down = side(point.y, box.top, box.bottom) ?: return null
    return CropGrip(across, down).takeIf { across != 0 || down != 0 }
}
