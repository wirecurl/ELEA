package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.announced
import elea.android.ui.photos.Labels
import elea.core.Full
import elea.core.SubjectKind
import elea.engine.Pixels
import elea.engine.Unsuited
import kotlinx.coroutines.delay

/** What makes more of a part of the photo, and where its masks can be gone on with. */
@Immutable
internal class Improving(
    val improvements: Improvements,
    val onAdjust: () -> Unit,
)

/** Chooses what is to look better, and where there is little height also [hasActions], which are for what was chosen. */
@Composable
internal fun PartChips(
    improving: Improving,
    hasActions: Boolean,
) = Row(Modifier.padding(end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
    val improvements = improving.improvements
    val label = stringResource(R.string.edit_improve)
    Row(
        Modifier
            .weight(1f)
            .horizontalScroll(rememberScrollState())
            .padding(start = 12.dp)
            .selectableGroup()
            .semantics { contentDescription = label },
        Arrangement.spacedBy(8.dp),
    ) {
        val searching = stringResource(R.string.edit_sky_searching)
        improvements.parts.forEach { part ->
            val isChosen = part == improvements.part
            FilterChip(
                selected = isChosen,
                onClick = { improvements.open(part) },
                label = { Text(stringResource(part.label), maxLines = 1) },
                modifier =
                    Modifier.semantics {
                        role = Role.RadioButton
                        if (part == Part.SKY && !isChosen && improvements.sought == Sought.Searching) {
                            stateDescription = searching
                        }
                    },
                leadingIcon = { EleaIcon(part.icon, null, size = 18.dp) },
                colors =
                    FilterChipDefaults.filterChipColors(
                        iconColor = MaterialTheme.colorScheme.onSurfaceVariant,
                        selectedLeadingIconColor = MaterialTheme.colorScheme.primary,
                    ),
            )
        }
    }
    if (hasActions && improvements.part != Part.PHOTO) Adjust(improving)
}

/** Goes on with the masks that the improvement is. */
@Composable
private fun Adjust(improving: Improving) =
    IconAction(
        R.drawable.lucide_sliders_horizontal,
        stringResource(R.string.edit_improve_adjust),
        enabled = improving.improvements.laid != null,
        onClick = improving.onAdjust,
    )

/** What can be made of the chosen part of the photo, and how strong that is. */
@Composable
internal fun ImprovementControls(
    state: EditorState,
    improving: Improving,
    labels: Labels,
    space: LookSpace,
) {
    val improvements = improving.improvements
    val offers = improvements.offers
    val isLow = space == LookSpace.BESIDE
    Row(
        Modifier.heightIn(min = if (isLow) 0.dp else 48.dp).padding(start = 24.dp, end = 8.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        if (improvements.sought == Sought.Searching) CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp)
        Told(improvements, labels, Modifier.weight(1f), isShown = offers.isNotEmpty())
        if (!isLow) Adjust(improving)
    }
    if (offers.isEmpty()) {
        Nothing(improvements, labels, space.ratio)
    } else {
        Tiles(improvements, offers, space.ratio)
    }
    val dial = improvements.strength(labels)
    AmountSlider(
        state,
        // Without one it is there as well, so that the photo stays put.
        dial ?: strengthOf(state, labels),
        Modifier.padding(horizontal = 24.dp),
        isInLine = space != LookSpace.BELOW && fitsInLine(),
        enabled = dial != null,
    )
}

/** Says what there is to say of the part, to those who do not see it also what was taken away. */
@Composable
private fun Told(
    improvements: Improvements,
    labels: Labels,
    modifier: Modifier,
    isShown: Boolean,
) {
    LaunchedEffect(improvements.gone) {
        delay(READ_OUT)
        improvements.forgetGone()
    }
    val told = improvements.told(labels)
    val gone = improvements.gone?.let { stringResource(R.string.history_mask_removed, stringResource(it.label)) }
    // It stays, for only what changes in it is read out, and nothing without a height is.
    Box(
        modifier.heightIn(min = 1.dp).announced().semantics { (gone ?: told)?.let { contentDescription = it } },
    ) {
        if (told != null && isShown) {
            Text(
                told,
                Modifier.clearAndSetSemantics {},
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
}

@Composable
private fun Improvements.told(labels: Labels): String? =
    when (val sought = sought) {
        Sought.Searching -> {
            stringResource(R.string.edit_sky_searching)
        }

        Sought.None -> {
            stringResource(R.string.edit_sky_none)
        }

        Sought.Full -> {
            Full.SUBJECTS.told(labels)
        }

        is Sought.Failed -> {
            stringResource(sought.problem.textOf(SubjectKind.SKY))
        }

        is Sought.Found -> {
            val full = offers.firstNotNullOfOrNull { it.full }?.told(labels)
            (listOfNotNull(full) + unsuited.map { stringResource(it.text) }).joinToString(" ").ifEmpty { null }
        }
    }

private val Unsuited.text: Int
    @StringRes
    get() =
        when (this) {
            Unsuited.WHITE -> R.string.edit_improve_white
            Unsuited.DARK -> R.string.edit_improve_dark
            Unsuited.GLOWING -> R.string.edit_improve_glowing
            Unsuited.NO_BLUE -> R.string.edit_improve_no_blue
            Unsuited.NO_CLOUDS -> R.string.edit_improve_no_clouds
            Unsuited.ONLY_BLUE -> R.string.edit_improve_only_blue
            Unsuited.GREENISH -> R.string.edit_improve_greenish
            Unsuited.ALONE -> R.string.edit_improve_alone
            Unsuited.COLOURLESS -> R.string.edit_improve_colourless
        }

/** In the place of the tiles, why there are none. */
@Composable
private fun Nothing(
    improvements: Improvements,
    labels: Labels,
    ratio: Float,
) = Box(Modifier.fillMaxWidth().padding(horizontal = 24.dp), Alignment.Center) {
    Tile("", null, isChosen = false, Modifier.width(tileWidth()).alpha(0f).clearAndSetSemantics {}, ratio) {}
    Column(horizontalAlignment = Alignment.CenterHorizontally) {
        Text(
            improvements.told(labels).orEmpty(),
            Modifier.clearAndSetSemantics {},
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyMedium,
        )
        if ((improvements.sought as? Sought.Failed)?.problem?.passes == true) {
            TextButton(improvements::retry) { Text(stringResource(R.string.try_again)) }
        }
    }
}

@Composable
private fun Tiles(
    improvements: Improvements,
    offers: List<Improvements.Offer>,
    ratio: Float,
) {
    val label = stringResource(improvements.part.label)
    val laid = improvements.laid?.improvement
    Row(
        Modifier
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 12.dp)
            .selectableGroup()
            .semantics { contentDescription = label },
    ) {
        offers.forEach { offer ->
            var picture by remember(improvements, offer.improvement) { mutableStateOf<Pixels?>(null) }
            LaunchedEffect(improvements, offer.step) { improvements.picture(offer)?.let { picture = it } }
            Tile(
                stringResource(offer.improvement?.label ?: R.string.look_none),
                picture,
                isChosen = offer.improvement == laid,
                Modifier.width(tileWidth()),
                ratio,
                enabled = offer.step != null,
                lines = 2,
            ) { improvements.choose(offer) }
        }
    }
}
