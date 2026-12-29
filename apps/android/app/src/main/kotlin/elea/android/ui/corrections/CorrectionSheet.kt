package elea.android.ui.corrections

import androidx.annotation.DrawableRes
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.State
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.FormSheet
import elea.android.ui.photos.Labels
import elea.core.ApiException
import elea.store.Asset
import elea.store.Coordinates
import elea.store.Library
import elea.store.Metadata
import elea.store.Moment
import elea.store.QueuedLocation

/** Asks what the open question of [edits] is about. */
@Composable
internal fun CorrectionQuestions(
    library: Library,
    edits: CorrectionEdits,
    labels: Labels,
) {
    when (val question = edits.question) {
        null -> {}

        is CorrectionQuestion.Time -> {
            TimeSheet(question, library, edits, labels)
        }

        is CorrectionQuestion.Location -> {
            LocationSheet(question, library, edits, labels)
        }

        is CorrectionQuestion.Contents -> {
            ContentsSheet(question, library, edits)
        }
    }
}

/** What the server says of the asset with this [key], again with every change of [state]; the last answer stays without it. */
@Composable
internal fun rememberMetadata(
    library: Library,
    key: Long?,
    vararg state: Any?,
): State<Metadata?> =
    produceState(null, library, key, *state) {
        try {
            if (key != null) value = library.metadata(key)
        } catch (_: ApiException) {
            // The rest is there all the same.
        }
    }

/** Where an [asset] was taken, as far as the phone knows; the server's [metadata] lags behind what waits for it. */
internal fun positionOf(
    asset: Asset,
    metadata: Metadata?,
): Coordinates? =
    when (val queued = asset.queuedLocation) {
        is QueuedLocation.At -> queued.position
        QueuedLocation.None, QueuedLocation.AsBefore -> null
        null -> metadata?.location
    }

/**
 * Whether an [asset] is known to have no location. The phone mirrors places only: without the server's [metadata] there
 * may be a position with no place near it.
 */
internal fun isNowhere(
    asset: Asset,
    metadata: Metadata?,
): Boolean =
    asset.place == null &&
        when (asset.queuedLocation) {
            is QueuedLocation.At, QueuedLocation.AsBefore -> false
            QueuedLocation.None -> true
            null -> metadata != null && metadata.location == null
        }

/** Says that an [asset] has no location, or none that is known. */
@Composable
internal fun noLocation(
    asset: Asset,
    metadata: Metadata?,
): String =
    stringResource(
        if (isNowhere(asset, metadata)) R.string.correct_location_none else R.string.correct_location_unknown,
    )

/** Says of a corrected time what the file has: a [moment] or none. */
@Composable
internal fun timeInFile(
    moment: Moment?,
    labels: Labels,
): String =
    if (moment == null) {
        stringResource(R.string.correct_time_corrected_none)
    } else {
        stringResource(R.string.correct_time_corrected, labels.exactly(moment))
    }

/** Says of a corrected location what the file has: a [position] or none. */
@Composable
internal fun locationInFile(
    position: Coordinates?,
    labels: Labels,
): String =
    if (position == null) {
        stringResource(R.string.correct_location_corrected_none)
    } else {
        stringResource(R.string.correct_location_corrected, labels.coordinates(position.latitude, position.longitude))
    }

@Composable
internal fun FileValue(text: String) =
    Text(text, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)

/** A sheet to correct something in, which stays open while the server is busy; [fills] as in a [FormSheet]. */
@Composable
internal fun CorrectionSheet(
    title: String,
    description: String,
    edits: CorrectionEdits,
    canSave: Boolean,
    onSave: () -> Unit,
    fills: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) = FormSheet(
    title,
    description,
    stringResource(R.string.save),
    canSave,
    edits.busy,
    edits.failure?.correctionText(LocalResources.current),
    onSave,
    edits::dismiss,
    stays = edits.busy,
    fills,
    content,
)

/** What something was and what it becomes, with the [term] it is told by if there are several. */
internal class Becomes(
    val before: String,
    val after: String,
    val term: Int? = null,
)

/** What was and what will be, before it is saved; [note] says what is still open then. */
@Composable
internal fun BeforeAfter(
    changes: List<Becomes>,
    modifier: Modifier = Modifier,
    note: String? = null,
) = Surface(
    modifier.fillMaxWidth(),
    shape = MaterialTheme.shapes.large,
    color = MaterialTheme.colorScheme.surfaceContainerHighest,
) {
    Column(Modifier.padding(16.dp), Arrangement.spacedBy(12.dp)) {
        Text(
            stringResource(R.string.correct_before_after),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelMedium,
        )
        changes.forEach { change ->
            val whole = stringResource(R.string.correct_becomes, change.before, change.after)
            val told = change.term?.let { stringResource(it, whole) } ?: whole
            Column(Modifier.clearAndSetSemantics { contentDescription = told }) {
                Text(
                    change.term?.let { stringResource(it, change.before) } ?: change.before,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                )
                Text("→ ${change.after}", style = MaterialTheme.typography.titleMedium)
            }
        }
        if (note != null) {
            Text(note, color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/** Opens the picker of a field that takes no typing; the [value] is what was picked so far. */
@Composable
internal fun FieldButton(
    label: String,
    value: String,
    @DrawableRes icon: Int,
    modifier: Modifier = Modifier,
    onClick: () -> Unit,
) = OutlinedCard(
    onClick,
    modifier.fillMaxWidth().semantics(mergeDescendants = true) { role = Role.Button },
    shape = MaterialTheme.shapes.large,
    colors = CardDefaults.outlinedCardColors(containerColor = Color.Transparent),
    border = BorderStroke(1.dp, MaterialTheme.colorScheme.outline),
) {
    Row(
        Modifier.heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 8.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(
                label,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.labelMedium,
            )
            Text(value, style = MaterialTheme.typography.bodyLarge)
        }
        EleaIcon(icon, null, size = 20.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
    }
}

/** A way that is not the main one. */
@Composable
internal fun OtherButton(
    text: String,
    enabled: Boolean,
    onClick: () -> Unit,
) = OutlinedButton(onClick, enabled = enabled) { Text(text) }
