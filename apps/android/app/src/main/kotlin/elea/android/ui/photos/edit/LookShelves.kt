package elea.android.ui.photos.edit

import android.content.res.Resources
import androidx.annotation.StringRes
import elea.android.R
import elea.android.ui.photos.Labels
import elea.engine.Offer
import elea.engine.Style

private const val BUILT_IN = "builtIn"
private const val UNGROUPED = "ungrouped"
private const val GROUP = "group:"

/** Looks or presets that are shown together, by name except for the built-in ones. */
internal data class Shelf(
    /** Stays the same while there is something on it. */
    val key: String,
    /** That of a group of presets. */
    val group: String? = null,
    val offers: List<Offer>,
) {
    fun name(resources: Resources): String =
        group ?: resources.getString(if (key == BUILT_IN) R.string.looks_built_in else R.string.looks_ungrouped)
}

/** The built-in looks, then each group of presets by name, and then those in none. */
internal fun List<Offer>.shelves(order: Comparator<Any>): List<Shelf> {
    val (looks, presets) = filterNot { it.isCorrection }.partition { it.look != null }
    val groups = presets.sortedWith(compareBy(order) { it.name.orEmpty() }).groupBy { it.group }
    return listOf(Shelf(BUILT_IN, offers = looks)) +
        groups.keys
            .filterNotNull()
            .sortedWith(order)
            .map { Shelf(GROUP + it, it, groups.getValue(it)) } +
        listOfNotNull(groups[null]?.let { Shelf(UNGROUPED, offers = it) })
}

/** What an offer is called. */
internal fun Offer.title(resources: Resources): String =
    when {
        name != null -> name.orEmpty()
        isCorrection -> resources.getString(R.string.look_auto)
        else -> lookName(look.orEmpty(), resources)
    }

/** What the style of a photo is called, wherever it is from. */
internal fun Style.title(resources: Resources): String =
    name ?: if (isCorrection) {
        resources.getString(R.string.look_auto)
    } else {
        look?.let { lookName(it, resources) } ?: resources.getString(R.string.history_preset_unnamed)
    }

/** What a built-in look is called; one of a later version by its [key]. */
internal fun lookName(
    key: String,
    resources: Resources,
): String = LOOKS[key]?.let(resources::getString) ?: key

private val LOOKS =
    mapOf(
        "clear" to R.string.look_clear,
        "portrait" to R.string.look_portrait,
        "golden" to R.string.look_golden,
        "soft" to R.string.look_soft,
        "faded" to R.string.look_faded,
        "deep" to R.string.look_deep,
        "dusk" to R.string.look_dusk,
        "nordic" to R.string.look_nordic,
        "meadow" to R.string.look_meadow,
        "slate" to R.string.look_slate,
        "ember" to R.string.look_ember,
        "silver" to R.string.look_silver,
        "charcoal" to R.string.look_charcoal,
        "mist" to R.string.look_mist,
        "umber" to R.string.look_umber,
    )

/** What a preset does not do as its file says, in whole sentences. */
internal fun List<Offer.Note>.told(
    resources: Resources,
    labels: Labels,
): List<String> {
    fun sentence(
        @StringRes text: Int,
        notes: List<Offer.Note>,
    ) = notes.takeIf { it.isNotEmpty() }?.let { all ->
        resources.getString(text, labels.list(all.map { it.name(resources) }))
    }
    // It is drawn, but only close to what the program the file is from would draw.
    val (close, left) = partition { it.kind == "parametricCurve" }
    return listOfNotNull(sentence(R.string.preset_left_out, left), sentence(R.string.preset_close, close))
}

private fun Offer.Note.name(resources: Resources): String =
    when (kind) {
        "profile" if detail != null -> resources.getString(R.string.preset_note_profile, detail)
        in NOTES -> resources.getString(NOTES.getValue(kind))
        else -> resources.getString(R.string.preset_note_other, detail ?: kind)
    }

private val NOTES =
    mapOf(
        "profile" to R.string.preset_note_profile_unnamed,
        "lookTable" to R.string.preset_note_look_table,
        "oldProcess" to R.string.preset_note_old_process,
        "whiteBalance" to R.string.preset_note_white_balance,
        "automatic" to R.string.preset_note_automatic,
        "masks" to R.string.preset_note_masks,
        "pointColor" to R.string.preset_note_point_color,
        "calibration" to R.string.preset_note_calibration,
        "texture" to R.string.preset_note_texture,
        "clarity" to R.string.preset_note_clarity,
        "dehaze" to R.string.preset_note_dehaze,
        "sharpening" to R.string.preset_note_sharpening,
        "noiseReduction" to R.string.preset_note_noise_reduction,
        "grain" to R.string.preset_note_grain,
        "vignette" to R.string.preset_note_vignette,
        "lensCorrection" to R.string.preset_note_lens_correction,
        "lensBlur" to R.string.preset_note_lens_blur,
        "transform" to R.string.preset_note_transform,
        "crop" to R.string.preset_note_crop,
        "hdr" to R.string.preset_note_hdr,
        "parametricCurve" to R.string.preset_note_parametric_curve,
    )
