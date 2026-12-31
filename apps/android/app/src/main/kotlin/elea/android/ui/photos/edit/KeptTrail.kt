package elea.android.ui.photos.edit

import elea.core.Area
import elea.core.BrushStroke
import elea.core.CropRatio
import elea.core.Mask
import elea.core.Perspective
import elea.core.PhotoDraft
import elea.core.PhotoSize
import elea.core.RedEye
import elea.core.Retouch
import elea.core.RetouchSpot
import elea.engine.Colour
import kotlinx.serialization.Serializable
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import java.io.ByteArrayOutputStream
import java.util.zip.DeflaterOutputStream
import java.util.zip.InflaterInputStream

/** Numbers a draft is kept as. */
private const val NUMBERS = 13

/**
 * The most bytes of light, colour, masks and retouching to give Android with everything else it is asked to keep: it
 * ends an app that wants a megabyte of it.
 */
private const val MOST_BYTES = 300_000

/** The steps of an editor in what Android keeps while the app is gone. */
internal object KeptTrail {
    /** What the steps are drawn by, each stroke and spot once, as most of them have those of the one before. */
    @Serializable
    private class Drawn(
        val colours: List<String>,
        val strokes: List<BrushStroke>,
        val masks: List<List<Painted>>,
        val spots: List<RetouchSpot>,
        /** Which of the spots each step has. */
        val retouched: List<List<Int>>,
        val eyes: List<List<RedEye>>,
        /** Which steps are earlier edits. */
        val restored: List<Int> = emptyList(),
    )

    /** A mask and which of the strokes are its own. */
    @Serializable
    private class Painted(
        val shape: Mask,
        val strokes: List<Int>,
    )

    /** All of the [trail], or only its first and its present step where the others are too much. */
    fun save(trail: Trail): Any {
        val all = packed(trail.steps)
        val isTooMuch = all.size > MOST_BYTES && trail.steps.size > 2
        val kept = if (isTooMuch) shortened(trail) else trail
        return arrayListOf(
            kept.at,
            kept.before.toIntArray(),
            kept.ahead.toIntArray(),
            kept.steps.flatMap { it.draft.numbers() }.toDoubleArray(),
            if (isTooMuch) packed(kept.steps) else all,
        )
    }

    private fun shortened(trail: Trail): Trail {
        val steps = listOf(trail.steps.first(), trail.shown).distinct()
        return Trail(steps).to(steps.lastIndex)
    }

    /** The [kept] trail; null for that of another version of the app, which Android keeps through an update. */
    fun restore(kept: Any): Trail? {
        val (at, before, ahead, numbers, bytes) = kept as List<*>
        val drafts = (numbers as DoubleArray).toList().chunked(NUMBERS).map(::draftOf)
        val drawn = unpacked(bytes as ByteArray) ?: return null
        val steps =
            drafts.mapIndexed { step, draft ->
                val masks = drawn.masks[step].map { it.shape.copy(strokes = it.strokes.map(drawn.strokes::get)) }
                val retouch = Retouch(drawn.retouched[step].map(drawn.spots::get), drawn.eyes[step])
                Step(draft, Colour.of(drawn.colours[step]), masks, retouch, isRestored = step in drawn.restored)
            }
        return Trail(steps, (before as IntArray).toList(), at as Int, (ahead as IntArray).toList())
    }

    private fun packed(steps: List<Step>): ByteArray {
        val strokes = LinkedHashMap<BrushStroke, Int>()
        val spots = LinkedHashMap<RetouchSpot, Int>()

        fun of(mask: Mask) =
            Painted(mask.copy(strokes = emptyList()), mask.strokes.map { strokes.getOrPut(it) { strokes.size } })
        val masks = steps.map { it.masks.map(::of) }
        val retouched = steps.map { step -> step.retouch.spots.map { spots.getOrPut(it) { spots.size } } }
        val colours = steps.map { it.colour.text }
        val eyes = steps.map { it.retouch.eyes }
        val restored = steps.indices.filter { steps[it].isRestored }
        val drawn = Drawn(colours, strokes.keys.toList(), masks, spots.keys.toList(), retouched, eyes, restored)
        return ByteArrayOutputStream()
            .also { bytes ->
                DeflaterOutputStream(bytes).bufferedWriter().use { it.write(Json.encodeToString(drawn)) }
            }.toByteArray()
    }

    private fun unpacked(bytes: ByteArray): Drawn? =
        try {
            Json.decodeFromString(InflaterInputStream(bytes.inputStream()).bufferedReader().use { it.readText() })
        } catch (_: SerializationException) {
            null
        }

    private fun PhotoDraft.numbers(): List<Double> =
        listOf(size.width, size.height, if (mirrored) 1 else 0, quarterTurns, ratio.ordinal, if (upright) 1 else 0)
            .map(Int::toDouble) + listOf(straighten, perspective.vertical, perspective.horizontal) +
            listOf(area.left, area.top, area.width, area.height)

    private fun draftOf(numbers: List<Double>): PhotoDraft {
        val (width, height, mirrored, quarterTurns, ratio) = numbers.map(Double::toInt)
        return PhotoDraft(
            PhotoSize(width, height),
            mirrored == 1,
            quarterTurns,
            straighten = numbers[6],
            Perspective(numbers[7], numbers[8]),
            Area(numbers[9], numbers[10], numbers[11], numbers[12]),
            CropRatio.entries[ratio],
            upright = numbers[5] == 1.0,
        )
    }
}
