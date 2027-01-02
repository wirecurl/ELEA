package elea.android.ui.photos.edit

import elea.core.Mask
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.Retouch
import elea.core.RetouchSpot
import elea.engine.Base
import elea.engine.Colour
import elea.engine.PhotoDraft
import elea.engine.Stage
import elea.store.PhotoState
import kotlinx.serialization.json.Json

/** The most steps the editor keeps, which is as many as the server takes with one edit. */
private const val MOST_STEPS = 200

/** The server has all fields of an edit, and a later one maybe more. */
internal val EDITS =
    Json {
        encodeDefaults = true
        ignoreUnknownKeys = true
    }

/**
 * An edit on its way: how the photo is turned and cropped, its light and colour, those of parts of it, and its
 * retouching.
 */
internal data class Step(
    val draft: PhotoDraft,
    val colour: Colour = Colour.PLAIN,
    val masks: List<Mask> = emptyList(),
    val retouch: Retouch = Retouch.NONE,
    /** Whether it is an earlier edit that was gone back to, rather than made of the step before. */
    val isRestored: Boolean = false,
) {
    /** Whether it wants other light than that of the picture, somewhere at least. */
    val asksForLight: Boolean get() = colour.asksForLight(masks)

    val isOriginal: Boolean
        get() = draft.edit.isLike(PhotoEdit.NONE) && colour == Colour.PLAIN && masks.isEmpty() && retouch.isEmpty

    val stage: Stage get() = Stage(EDITS.encodeToString(draft.edit), colour.text, masks, retouch, isKnown = true)

    /** As the store has it. */
    val state: PhotoState get() = PhotoState(draft.edit, colour.text, masks, retouch)

    /** What its light and colour are drawn by, without what comes before and last. */
    val recipe: Recipe get() = Recipe(colour.developing(), masks.filterNot { it.isNeutral })

    fun with(spots: List<RetouchSpot>) = copy(retouch = retouch.copy(spots = spots))

    /** Which looks alike with another [base], as far as that can be. */
    fun startingFrom(base: Base): Step {
        if (colour.base == base) return this
        val (colour, masks) = colour.carried(base, masks)
        return copy(colour = colour, masks = masks)
    }

    /** Whether the photo shows the same in both. The ratio and the like are no part of it yet. */
    fun isLike(other: Step): Boolean =
        draft.edit.isLike(other.draft.edit) && colour == other.colour && masks == other.masks &&
            retouch == other.retouch

    companion object {
        /** That has a photo of [size] show as at that [stage]. */
        fun of(
            stage: Stage,
            size: PhotoSize,
        ) = stage.run { Step(PhotoDraft.of(EDITS.decodeFromString(geometry), size), Colour.of(colour), masks, retouch) }
    }
}

/**
 * The steps of an editor and which of them shows, as `crates/editing` keeps them. Going back only moves to another one:
 * nothing is taken out, so that the steps saved with the edit tell all of it.
 */
internal data class Trail(
    /** The first is the photo as it was opened. */
    val steps: List<Step>,
    /** For each of them the one an undo leads to. */
    val before: List<Int> = List(steps.size) { maxOf(it - 1, 0) },
    val at: Int = 0,
    /** Those a redo leads to, the next one last. */
    val ahead: List<Int> = emptyList(),
) {
    constructor(start: Step) : this(listOf(start))

    val shown: Step get() = steps[at]
    val canUndo: Boolean get() = at > 0
    val canRedo: Boolean get() = ahead.isNotEmpty()

    /** Goes on to a [step], unless the photo shows as that already. */
    fun with(step: Step): Trail {
        if (step.isLike(shown)) {
            val same = step.copy(isRestored = shown.isRestored)
            return copy(steps = steps.toMutableList().also { it[at] = same })
        }
        // The one gone back to follows those left behind, so that the steps read in order.
        val isBack = at != steps.lastIndex
        val told = if (isBack) steps + shown else steps
        val links = if (isBack) before + before[at] else before
        return Trail(told + step, links + told.lastIndex, told.size).within(MOST_STEPS)
    }

    /** Without the oldest steps beyond [most], but always with the first. What led to one of them leads to the first. */
    private fun within(most: Int): Trail {
        val gone = steps.size - most
        if (gone <= 0) return this
        val links = before.drop(1 + gone).map { maxOf(it - gone, 0) }
        return Trail(steps.take(1) + steps.drop(1 + gone), listOf(0) + links, at - gone)
    }

    fun undone(): Trail = if (canUndo) copy(at = before[at], ahead = ahead + at) else this

    fun redone(): Trail = if (canRedo) copy(at = ahead.last(), ahead = ahead.dropLast(1)) else this

    /** Goes to one of the [steps]; an undo leads on from there. */
    fun to(index: Int): Trail = if (index == at) this else copy(at = index, ahead = emptyList())

    /**
     * With one more step that starts from the light behind the photo, if what shows asks for that only since the photo was
     * opened or an earlier edit gone back to. Those stay as they are, and so does what this was undone for.
     */
    fun fromLight(): Trail {
        val isKept = shown.colour.base == Base.LIGHT || !shown.asksForLight || !asksAnew()
        val wasUndone = steps.indices.any { it != at && before[it] == at && steps[it].colour.base == Base.LIGHT }
        return if (isKept || wasUndone) this else with(shown.startingFrom(Base.LIGHT).copy(isRestored = false))
    }

    private fun asksAnew(): Boolean =
        generateSequence(at) { before[it] }
            .takeWhile { it > 0 && !steps[it].isRestored }
            .any { !steps[before[it]].asksForLight }

    /** With each step starting from the picture. */
    fun fromPicture(): Trail = copy(steps = steps.map { it.startingFrom(Base.PICTURE) })

    /** What the server is told of how the photo came to be what it shows. */
    fun toSend(): String = Stage.steps(steps.map { it.stage }, at)
}
