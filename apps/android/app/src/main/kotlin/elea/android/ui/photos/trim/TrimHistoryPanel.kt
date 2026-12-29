package elea.android.ui.photos.trim

import android.content.res.Resources
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.photos.Labels
import elea.android.ui.photos.edit.HistoryDescription
import elea.android.ui.photos.edit.HistoryMissing
import elea.android.ui.photos.edit.HistoryTitle
import elea.android.ui.photos.edit.HistoryWaiting
import elea.android.ui.photos.edit.unlessRefused
import elea.core.VideoTrim
import elea.store.TrimEntry

/** Something a video can go back to: an [entry] of its history, or for null all of it. */
internal class TrimVersion(
    val entry: TrimEntry?,
    val part: VideoTrim,
    /** Whether the editor shows this now; only the newest of several with the same part. */
    val isCurrent: Boolean,
)

/** The newest first, and all of the video last. */
internal fun versionsOf(
    entries: List<TrimEntry>,
    part: VideoTrim,
    wholeMs: Long,
): List<TrimVersion> {
    val whole = VideoTrim.whole(wholeMs)
    val all = entries.asReversed().map { it to (it.trim ?: whole) } + (null to whole)
    val current = all.indexOfFirst { it.second == part }
    return all.mapIndexed { index, (entry, then) -> TrimVersion(entry, then, index == current) }
}

private sealed interface Reading {
    data object Asked : Reading

    data object Failed : Reading

    class Done(
        val entries: List<TrimEntry>,
    ) : Reading
}

/** Every trim the video ever had, which [ask] gets, to go back to by a tap. */
@Composable
internal fun TrimHistoryPanel(
    state: TrimState,
    ask: suspend () -> List<TrimEntry>?,
    labels: Labels,
    onChoose: (VideoTrim) -> Unit,
    onClose: () -> Unit,
    modifier: Modifier = Modifier,
) {
    var tries by remember { mutableIntStateOf(0) }
    var reading by remember { mutableStateOf<Reading>(Reading.Asked) }
    LaunchedEffect(tries) {
        reading = Reading.Asked
        reading = unlessRefused(ask)?.let(Reading::Done) ?: Reading.Failed
    }
    Column(modifier) {
        HistoryTitle(onClose)
        LazyColumn(Modifier.fillMaxWidth().selectableGroup(), contentPadding = PaddingValues(bottom = 8.dp)) {
            item { Box(Modifier.padding(bottom = 8.dp)) { HistoryDescription() } }
            when (val read = reading) {
                Reading.Asked -> {
                    item { HistoryWaiting() }
                }

                Reading.Failed -> {
                    item { HistoryMissing { tries += 1 } }
                }

                is Reading.Done -> {
                    items(versionsOf(read.entries, state.part, state.wholeMs), key = { it.entry?.id ?: -1 }) {
                        Version(it, labels) { onChoose(it.part) }
                    }
                }
            }
        }
    }
}

@Composable
private fun Version(
    version: TrimVersion,
    labels: Labels,
    onChoose: () -> Unit,
) {
    val resources = LocalResources.current
    Row(
        Modifier
            .fillMaxWidth()
            .selectable(version.isCurrent, role = Role.RadioButton, onClick = onChoose)
            .heightIn(min = 64.dp)
            .padding(horizontal = 24.dp, vertical = 8.dp),
        Arrangement.spacedBy(12.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            val entry = version.entry
            Text(
                entry?.title(resources, labels) ?: resources.getString(R.string.history_original),
                style = MaterialTheme.typography.bodyLarge,
            )
            entry?.let {
                Text(
                    it.detail(resources, labels),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        }
        if (version.isCurrent) {
            EleaIcon(R.drawable.lucide_check, null, tint = MaterialTheme.colorScheme.primary)
        }
    }
}

private fun TrimEntry.title(
    resources: Resources,
    labels: Labels,
): String {
    val what =
        when (action) {
            "trimmed" -> null
            "reset" -> R.string.history_reset
            "undone" -> R.string.history_undone
            "takenOver" -> R.string.history_taken_over
            else -> R.string.history_unknown
        }
    val part =
        trim?.let {
            resources.getString(R.string.history_trimmed, labels.exactTime(it.startMs), labels.exactTime(it.endMs))
        }
    return listOfNotNull(what?.let(resources::getString), part).joinToString(": ")
}

private fun TrimEntry.detail(
    resources: Resources,
    labels: Labels,
): String =
    listOfNotNull(
        author?.name ?: resources.getString(R.string.history_author_gone),
        labels.momentHere(createdAt),
        if (undone) resources.getString(R.string.history_undone_since) else null,
    ).joinToString(" · ")
