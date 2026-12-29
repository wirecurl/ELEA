package elea.android.ui.photos.edit

import androidx.compose.runtime.Composable
import androidx.compose.runtime.MutableState
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import elea.android.ui.photos.decoding
import elea.core.Place
import elea.engine.AimedRange
import elea.engine.Colour
import elea.engine.ColourPart
import elea.engine.ColourRange
import elea.engine.RangePart
import elea.engine.patchAround
import elea.engine.rangesOf
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** How far a finger goes for one step, in dp. */
private const val STEP = 2f

/**
 * Once it [is on][isOn], a finger that goes up or down over the photo of [state] changes a [part] of the colour ranges
 * of what it began on, and a tap only chooses them.
 */
@Stable
internal class RangeTool(
    private val state: EditorState,
    private val density: Float,
    private val onTick: (HapticFeedbackType) -> Unit,
    chosen: MutableState<ColourRange> = mutableStateOf(ColourRange.RED),
) : StageTool {
    /** The one whose sliders show. */
    var range by chosen

    /** One of its own for each touch, and with one that moves its [pull]. */
    private class Press(
        val place: Place,
        val pull: Pull?,
    )

    var isOn by mutableStateOf(false)
        private set
    var part by mutableStateOf(ColourPart.SATURATION)

    /** The ranges of what was touched last: none where there is no colour, and null before that. */
    var aimed: List<ColourRange>? by mutableStateOf(null)
        private set

    /** Whether a finger changes them. */
    var isPulling by mutableStateOf(false)
        private set
    private var pressed: Press? by mutableStateOf(null)

    override val takesAll: Boolean get() = isOn

    fun turn(isOn: Boolean) {
        this.isOn = isOn
        aimed = null
        pressed = null
    }

    override fun strokeAt(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Stroke? {
        if (!isOn || at !in map) return null
        return Pull().also { pressed = Press(map.placeAt(at), it) }
    }

    override fun tap(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Boolean {
        if (isOn && at in map) pressed = Press(map.placeAt(at), null)
        return isOn
    }

    /** Goes by what [find] says of where it is touched, null beside the photo, until it is cancelled. */
    suspend fun follow(find: suspend (Place, Colour) -> List<AimedRange>?) =
        snapshotFlow { pressed }.filterNotNull().collect { press ->
            val found = find(press.place, state.colour) ?: return@collect
            // It was turned off meanwhile, or touched elsewhere.
            if (press !== pressed) return@collect
            aimed = found.map { it.range }
            aimed?.firstOrNull()?.let { range = it }
            press.pull?.hold(found)
        }

    /** All of it is one step of the edit. */
    private inner class Pull : Stroke {
        private val before = state.trail
        private var held = emptyList<PulledRange>()
        private var isOver = false
        private var from = 0f
        private var by = 0f

        fun hold(found: List<AimedRange>) {
            if (isOver || found.isEmpty()) return
            held =
                found.map { (range, share) ->
                    val setting = RangePart(range, part)
                    PulledRange(setting, state.colour[setting], share)
                }
            state.begin()
            isPulling = true
            show()
        }

        override fun begin(at: Offset) {
            from = at.y
        }

        override fun move(
            to: Offset,
            isSure: Boolean,
        ) {
            by = (from - to.y) / density / STEP
            val main = held.firstOrNull()?.setting ?: return
            // Another finger can undo what it changes meanwhile.
            if (!state.isMoving) return
            val last = state.colour[main]
            show()
            val tick = Marks(main.range, main.mark, main.neutral).tick(last, state.colour[main])
            if (isSure && tick != null) onTick(tick)
        }

        private fun show() =
            state.show(
                held.fold(state.colour) { colour, (setting, from, share) ->
                    val value = (from + by * share).roundToInt().toDouble()
                    colour.with(setting, value.coerceIn(setting.range))
                },
            )

        override fun end() {
            isOver = true
            if (!isPulling) return
            state.end()
            isPulling = false
        }

        override fun cancel() {
            isOver = true
            if (!isPulling) return
            state.takeBack(before)
            isPulling = false
        }
    }
}

/** What a finger changes, what that was at first, and how far it goes along. */
private data class PulledRange(
    val setting: RangePart,
    val from: Double,
    val share: Double,
)

/** The ranges that change what is at a [place] of this photo under this [colour]; null beside it. */
internal suspend fun Negative.rangesAt(
    place: Place,
    colour: Colour,
): List<AimedRange>? =
    withContext(decoding) {
        patchAround(place, own.width, own.height)?.let { rangesOf(own.pixels(it), it, own.space, colour) }
    }

@Composable
internal fun rememberRangeTool(state: EditorState): RangeTool {
    val haptics = LocalHapticFeedback.current
    val density = LocalDensity.current.density
    val chosen = rememberSaveable { mutableStateOf(ColourRange.RED) }
    return remember(state, density, haptics) { RangeTool(state, density, haptics::performHapticFeedback, chosen) }
}
