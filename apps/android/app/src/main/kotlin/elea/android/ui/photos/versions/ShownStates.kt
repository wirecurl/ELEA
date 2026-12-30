package elea.android.ui.photos.versions

import android.content.res.Resources
import androidx.annotation.StringRes
import elea.android.R
import elea.android.ui.components.nameProblem
import elea.android.ui.photos.Labels
import elea.android.ui.photos.edit.title
import elea.engine.Colour
import elea.engine.Style
import elea.store.AssetEdit
import elea.store.MAX_VERSIONS
import elea.store.MAX_VERSION_NAME
import elea.store.PhotoState
import elea.store.PhotoVersion
import elea.store.VersionNames

/** Something a photo can show, which its [place] tells from the others. */
internal data class ShownState(
    val place: Place,
    val state: PhotoState,
    /** Whether the photo shows as this everywhere. */
    val isShown: Boolean,
    /** Whether this app knows all of it. Otherwise it can be neither drawn nor chosen here. */
    val isKnown: Boolean = state.isKnown,
) {
    sealed interface Place {
        /** What the photo shows when that is neither a version nor the original. */
        data object Now : Place

        data class Named(
            val name: String,
        ) : Place

        data object Original : Place
    }

    val name: String? get() = (place as? Place.Named)?.name
}

/**
 * What a photo with this [edit] can show: its [versions] in their order, after what it shows now if that is none of them,
 * and last the original.
 */
internal fun statesOf(
    edit: AssetEdit?,
    versions: List<PhotoVersion>,
): List<ShownState> {
    val now = edit?.let { ShownState(ShownState.Place.Now, it.photoState, isShown = true, it.isKnown) }
    val isOriginal = now == null || (now.isKnown && now.state.isOriginal)
    val kept = versions.map { ShownState(ShownState.Place.Named(it.name), it.state, it.isShown) }
    val original = ShownState(ShownState.Place.Original, PhotoState.ORIGINAL, isOriginal)
    return listOfNotNull(now?.takeUnless { isOriginal || kept.any { it.isShown } }) + kept + original
}

internal val AssetEdit.photoState: PhotoState get() = PhotoState(settings, colour, masks, retouch)

/** The version a [state] is kept as, if it is. */
internal fun List<PhotoVersion>.of(state: PhotoState): PhotoVersion? =
    firstOrNull { isAlike(it.state.text, state.text) }

/** Finds names for versions, in the language of the app. */
internal class VersionNaming(
    /** What the version with a number is called. */
    private val numbered: (Int) -> String,
    private val titleOf: (Style) -> String,
) {
    constructor(resources: Resources, labels: Labels) : this(
        { resources.getString(R.string.version_numbered, labels.number(it)) },
        { it.title(resources) },
    )

    /** "Version 1" or the first after it that is not [taken]. */
    fun free(taken: Collection<String>): String =
        generateSequence(1) { it + 1 }
            .map(numbered)
            .first { it !in taken }

    /** A name to begin with for a state in this [colour]: that of its look, unless it is [taken]. */
    fun suggested(
        colour: String,
        taken: Collection<String>,
    ): String {
        val look = Colour.of(colour).style?.let(titleOf)
        return look?.takeUnless { it in taken || versionNameProblem(it) != null } ?: free(taken)
    }
}

/** The names that saving [after] in place of [before] gives, for a photo with these [versions]. */
internal class SavedNames(
    before: PhotoState,
    private val after: PhotoState,
    versions: List<PhotoVersion>,
    private val naming: VersionNaming,
) {
    private val taken = versions.map { it.name }

    /** The one it has already. */
    val own: String? = versions.of(after)?.name

    /** Whether what was before has to be given one to be kept. */
    private val needsEarlier =
        !before.isOriginal && !isAlike(before.text, after.text) && versions.of(before) == null

    val suggested: String
        get() = own ?: naming.suggested(after.colour, if (needsEarlier) taken + naming.free(taken) else taken)

    /** With the one for what was before, if there is room for both. */
    fun with(name: String): VersionNames {
        val all = taken + name
        return VersionNames(name, if (needsEarlier && all.toSet().size < MAX_VERSIONS) naming.free(all) else null)
    }
}

/** What is wrong with the name of a version, if anything. */
@StringRes
internal fun versionNameProblem(name: String): Int? =
    nameProblem(name, MAX_VERSION_NAME, tooLong = R.string.version_name_too_long)

/** The same for a state that has none of the names that are [taken] yet: it may take one, but not be one too many. */
@StringRes
internal fun newVersionNameProblem(
    name: String,
    taken: Collection<String>,
): Int? =
    versionNameProblem(name)
        ?: R.string.refused_versions_full.takeIf { taken.size >= MAX_VERSIONS && name !in taken }

/** The same for another name of the version called [old]. */
@StringRes
internal fun renamedVersionProblem(
    name: String,
    old: String,
    taken: Collection<String>,
): Int? = versionNameProblem(name) ?: R.string.version_taken.takeIf { name != old && name in taken }
