package elea.android.ui.photos.trim

import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.listSaver
import androidx.compose.runtime.setValue
import elea.core.VideoTrim

/** Both edges are set to so many milliseconds. */
internal const val STEP = 100L

/** Which part of a video of [wholeMs] an editor shows, with the [steps] there, of which it is [at] one. */
@Stable
internal class TrimState private constructor(
    val wholeMs: Long,
    steps: List<VideoTrim>,
    at: Int,
) {
    constructor(wholeMs: Long, saved: VideoTrim) : this(wholeMs, listOf(saved), 0)

    private var steps by mutableStateOf(steps)
    private var at by mutableIntStateOf(at)

    /** Also what a finger has yet to let go of. */
    var part by mutableStateOf(steps[at])
        private set

    val canUndo: Boolean get() = at > 0
    val canRedo: Boolean get() = at < steps.lastIndex
    val isChanged: Boolean get() = part != steps.first()
    val isWhole: Boolean get() = part.isWhole(wholeMs)

    /** Moves the start or the end as near to [atMs] as the other one allows. */
    fun move(
        edge: Edge,
        atMs: Long,
    ) {
        // The last step may be shorter than the others.
        val place = if (atMs > wholeMs - STEP / 2) wholeMs else (atMs + STEP / 2).floorDiv(STEP) * STEP
        part =
            when (edge) {
                Edge.START -> part.startingAt(place, wholeMs)
                Edge.END -> part.endingAt(place, wholeMs)
            }
    }

    /** Ends a move, which then is a step to go back to. */
    fun settle() {
        if (part == steps[at]) return
        steps = steps.take(at + 1) + part
        at += 1
    }

    fun change(part: VideoTrim) {
        this.part = part
        settle()
    }

    fun undo() = goTo(at - 1)

    fun redo() = goTo(at + 1)

    private fun goTo(step: Int) {
        // A finger may still be moving one.
        settle()
        at = step.coerceIn(steps.indices)
        part = steps[at]
    }

    companion object {
        val Saver: Saver<TrimState, Any> =
            listSaver(
                save = { state ->
                    listOf(state.wholeMs, state.at.toLong()) + state.steps.flatMap { listOf(it.startMs, it.endMs) }
                },
                restore = { saved ->
                    val steps = saved.drop(2).chunked(2) { (start, end) -> VideoTrim(start, end) }
                    TrimState(saved[0], steps, saved[1].toInt())
                },
            )
    }
}

/** What of a part is moved. */
internal enum class Edge { START, END }

internal fun VideoTrim.at(edge: Edge): Long = if (edge == Edge.START) startMs else endMs
