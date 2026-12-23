package elea.android.ui.search

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.people.FaceImage
import elea.android.ui.people.choices
import elea.android.ui.people.label
import elea.android.ui.people.matching
import elea.android.ui.photos.Labels
import elea.store.PersonSummary
import elea.store.SearchQuery
import kotlinx.coroutines.launch

/**
 * Whom a search can ask for beside those with the ids [chosen]: people with a name who are not hidden, and once there
 * is one only those of the same library, since no photo is in both.
 */
internal fun askable(
    people: List<PersonSummary>,
    chosen: List<String>,
    order: Comparator<in String>,
): List<PersonSummary> {
    val library = people.firstOrNull { it.person.id in chosen }?.person?.isShared
    return people
        .choices(order)
        .filter { it.person.id in chosen || !it.person.isHidden }
        .filter { library == null || it.person.isShared == library }
}

/** Asks who of [people] has to be in the photos, all at once. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun PeopleSheet(
    people: List<PersonSummary>,
    current: List<String>,
    marksShared: Boolean,
    labels: Labels,
    onChoose: (List<String>) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val field = rememberTextFieldState()
    var chosen by rememberSaveable { mutableStateOf(current) }
    val all = remember(people, chosen, labels) { askable(people, chosen, labels.sorting()) }
    val shown = all.matching(field.text)
    val isFull = chosen.size >= SearchQuery.MAX_PEOPLE
    val done = {
        onChoose(chosen)
        scope.launch { sheet.hide() }.invokeOnCompletion { onDismiss() }
        Unit
    }
    ModalBottomSheet(onDismiss, sheetState = sheet, containerColor = MaterialTheme.colorScheme.surfaceContainer) {
        BoxWithConstraints {
            // A phone held sideways has no room for the button beside the keyboard: it scrolls with the rest.
            val cramped = maxHeight < 320.dp
            val button: @Composable () -> Unit = {
                Button(
                    done,
                    Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 12.dp).heightIn(min = 52.dp),
                ) { Text(stringResource(R.string.search_people_show)) }
            }
            Column {
                LazyColumn(Modifier.weight(1f, fill = false)) {
                    item {
                        Column(Modifier.padding(horizontal = 24.dp), Arrangement.spacedBy(4.dp)) {
                            Text(
                                stringResource(R.string.search_people_title),
                                Modifier.semantics { heading() },
                                style = MaterialTheme.typography.titleLarge,
                            )
                            Text(
                                when {
                                    all.isEmpty() -> {
                                        stringResource(R.string.search_people_none)
                                    }

                                    isFull -> {
                                        val most = labels.number(SearchQuery.MAX_PEOPLE)
                                        stringResource(R.string.search_people_most, most)
                                    }

                                    else -> {
                                        stringResource(R.string.search_people_text)
                                    }
                                },
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.bodyMedium,
                            )
                            if (all.isNotEmpty()) {
                                OutlinedTextField(
                                    field,
                                    Modifier.fillMaxWidth().padding(vertical = 8.dp),
                                    label = { Text(stringResource(R.string.person_find)) },
                                    leadingIcon = { EleaIcon(R.drawable.lucide_search, null) },
                                    lineLimits = TextFieldLineLimits.SingleLine,
                                    shape = MaterialTheme.shapes.large,
                                )
                            }
                        }
                    }
                    items(shown, key = { it.person.id }) {
                        val id = it.person.id
                        val isChosen = id in chosen
                        PersonRow(it, isChosen, enabled = isChosen || !isFull, marksShared, labels) {
                            chosen = if (isChosen) chosen - id else chosen + id
                        }
                    }
                    if (shown.isEmpty() && all.isNotEmpty()) {
                        item {
                            Text(
                                stringResource(R.string.person_none_found),
                                Modifier.padding(horizontal = 24.dp, vertical = 16.dp),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.bodyLarge,
                            )
                        }
                    }
                    if (cramped) item { button() }
                }
                if (!cramped) button()
            }
        }
    }
}

@Composable
private fun PersonRow(
    summary: PersonSummary,
    chosen: Boolean,
    enabled: Boolean,
    marksShared: Boolean,
    labels: Labels,
    onToggle: () -> Unit,
) = Row(
    Modifier
        .fillMaxWidth()
        .toggleable(chosen, enabled, Role.Checkbox) { onToggle() }
        .heightIn(min = 60.dp)
        .padding(horizontal = 24.dp, vertical = 6.dp),
    Arrangement.spacedBy(16.dp),
    Alignment.CenterVertically,
) {
    Checkbox(chosen, onCheckedChange = null, enabled = enabled)
    FaceImage(summary.face, Modifier.size(44.dp))
    Column {
        Text(
            summary.person.label(),
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.titleMedium,
        )
        val library = stringResource(R.string.library_shared).takeIf { marksShared && summary.person.isShared }
        Text(
            listOfNotNull(labels.count(R.plurals.timeline_count, summary.count), library).joinToString(" · "),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}
