package elea.android.ui.photos.edit

import android.content.res.Resources
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.photos.Labels
import elea.android.ui.photos.versions.KeepVersionDialog
import elea.android.ui.photos.versions.KeptVersions
import elea.engine.History
import elea.store.PhotoState
import kotlinx.coroutines.launch

/** How wide and high the photo of a row is. */
internal val HistoryTile = 48.dp

/** What the photo went through, to go back to by a tap, which shows on the photo at once. */
@Composable
internal fun HistoryPanel(
    history: EditHistory,
    /** Null where the server keeps none. */
    versions: KeptVersions?,
    labels: Labels,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val scope = rememberCoroutineScope()
    val list = rememberLazyListState()
    val rows = history.rows
    LaunchedEffect(history) { history.read() }
    LaunchedEffect(history, history.reading, versions?.all) { versions?.let { history.name(it.all) } }
    var named: PhotoState? by remember { mutableStateOf(null) }
    val onMark: ((EditHistory.Row) -> Unit)? =
        versions?.let { { row -> if (row.kept == null) named = history.stateOf(row.place) else it.drop(row.kept) } }
    // What was gone back to is a new step at the top, below the first text.
    val steps = (rows.firstOrNull()?.place as? EditHistory.Place.Since)?.step ?: 0
    LaunchedEffect(steps) { if (steps > 0) list.animateScrollToItem(1) }
    Column(modifier) {
        HistoryTitle(onClose)
        LazyColumn(
            Modifier.fillMaxWidth().selectableGroup(),
            list,
            contentPadding = PaddingValues(bottom = 8.dp),
        ) {
            item { HistoryDescription() }
            val (saved, since) = rows.partition { it.isSaved }
            if (since.isNotEmpty()) section(R.string.history_now, since, history, labels, onMark)
            when (history.reading) {
                EditHistory.Reading.ASKED -> item { HistoryWaiting() }
                EditHistory.Reading.FAILED -> item { HistoryMissing { scope.launch { history.read() } } }
                EditHistory.Reading.DONE -> section(R.string.history_saved, saved, history, labels, onMark)
            }
        }
    }
    val state = named
    if (state != null && versions != null) {
        KeepVersionDialog(state.colour, versions.all, labels, onDismiss = { named = null }) {
            named = null
            versions.keep(it, state)
        }
    }
}

@Composable
internal fun HistoryTitle(onClose: () -> Unit) =
    Row(Modifier.padding(start = 24.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(
            stringResource(R.string.history_title),
            Modifier.weight(1f).semantics { heading() },
            style = MaterialTheme.typography.titleMedium,
        )
        IconAction(R.drawable.lucide_chevron_down, stringResource(R.string.history_close), onClick = onClose)
    }

@Composable
internal fun HistoryDescription() =
    Text(
        stringResource(R.string.history_description),
        Modifier.padding(horizontal = 24.dp),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyMedium,
    )

private fun LazyListScope.section(
    title: Int,
    rows: List<EditHistory.Row>,
    history: EditHistory,
    labels: Labels,
    onMark: ((EditHistory.Row) -> Unit)?,
) {
    item(title) {
        Text(
            stringResource(title),
            Modifier.padding(horizontal = 24.dp, vertical = 8.dp).semantics { heading() },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.labelLarge,
        )
    }
    items(rows, key = { it.place.toString() }) { HistoryRow(it, history, labels, onMark) }
}

@Composable
internal fun HistoryWaiting() =
    Box(Modifier.fillMaxWidth().padding(16.dp), Alignment.Center) { CircularProgressIndicator(Modifier.size(24.dp)) }

@Composable
internal fun HistoryMissing(onRetry: () -> Unit) =
    Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp)) {
        Text(
            stringResource(R.string.history_missing),
            Modifier.padding(horizontal = 12.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
        TextButton(onRetry) { Text(stringResource(R.string.try_again)) }
    }

@Composable
private fun HistoryRow(
    row: EditHistory.Row,
    history: EditHistory,
    labels: Labels,
    /** Keeps what is saved as a version, or no longer. */
    onMark: ((EditHistory.Row) -> Unit)?,
) {
    val resources = LocalResources.current
    val isOnTheWay = (row.place as? EditHistory.Place.Saved)?.step != null
    val withSteps = row.version?.takeIf { it.steps.isNotEmpty() }
    val canMark = onMark != null && (row.kept != null || row.canKeep)
    val end = if (row.isCurrent || canMark || withSteps != null) 8.dp else 24.dp
    Row(
        Modifier
            .fillMaxWidth()
            .selectable(row.isCurrent, row.isKnown, Role.RadioButton) { history.goTo(row) }
            .heightIn(min = 64.dp)
            .padding(start = if (isOnTheWay) 48.dp else 24.dp, end = end)
            .alpha(if (row.isKnown) 1f else 0.6f),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Picture(row, history)
        Column(Modifier.weight(1f).padding(vertical = 8.dp)) {
            val title = row.title(resources, labels)
            Text(row.kept?.name ?: title, style = MaterialTheme.typography.bodyLarge)
            row.version?.let {
                Text(
                    listOfNotNull(title.takeIf { row.kept != null }, it.detail(resources, labels)).joinToString(" · "),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        }
        if (row.isCurrent) {
            // Without a button after it, it is below that of the panel.
            Box(Modifier.width(if (withSteps == null && !canMark) 48.dp else 24.dp), Alignment.Center) {
                EleaIcon(R.drawable.lucide_check, null, tint = MaterialTheme.colorScheme.primary)
            }
        }
        if (onMark != null && canMark) {
            val (icon, name) =
                if (row.kept == null) {
                    R.drawable.lucide_bookmark to R.string.version_keep
                } else {
                    R.drawable.lucide_bookmark_check to R.string.version_drop
                }
            IconAction(icon, stringResource(name)) { onMark(row) }
        }
        withSteps?.let { version ->
            val (icon, name) =
                if (row.isOpen) {
                    R.drawable.lucide_chevron_up to stringResource(R.string.history_steps_hide)
                } else {
                    R.drawable.lucide_chevron_down to labels.count(R.plurals.history_steps, version.steps.size)
                }
            IconAction(icon, name) { history.toggle(version) }
        }
    }
}

@Composable
private fun Picture(
    row: EditHistory.Row,
    history: EditHistory,
) {
    // Whatever else comes with the row leaves the photo as it is.
    val picture by produceState<ImageBitmap?>(null, history, row.place, row.words) {
        value = history.tile(row)?.toBitmap()?.asImageBitmap()
    }
    Box(
        Modifier
            .size(HistoryTile)
            .clip(MaterialTheme.shapes.small)
            .background(MaterialTheme.colorScheme.surfaceContainerHighest),
    ) {
        picture?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
    }
}

private fun EditHistory.Row.title(
    resources: Resources,
    labels: Labels,
): String =
    when {
        words != null -> words.told(resources, labels)
        place == EditHistory.Place.Original -> resources.getString(R.string.history_original)
        else -> resources.getString(R.string.history_opened)
    }

private fun History.Version.detail(
    resources: Resources,
    labels: Labels,
): String =
    listOfNotNull(
        author ?: resources.getString(R.string.history_author_gone),
        labels.momentHere(createdAt * 1000),
        if (isUndone) resources.getString(R.string.history_undone_since) else null,
    ).joinToString(" · ")
