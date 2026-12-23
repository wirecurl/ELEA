package elea.android.ui.search

import androidx.annotation.DrawableRes
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DateRangePicker
import androidx.compose.material3.DisplayMode
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDateRangePickerState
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
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.components.Choice
import elea.android.ui.components.EleaIcon
import elea.android.ui.people.label
import elea.android.ui.photos.Labels
import elea.android.ui.photos.rememberLabels
import elea.store.Kind
import elea.store.Library
import elea.store.Scope
import elea.store.SearchQuery
import elea.store.Subject
import kotlinx.coroutines.launch
import java.time.LocalDate
import java.time.ZoneOffset

/** What a filter asks for in a place of its own. */
private enum class Asks { PEOPLE, PLACE, DATES }

/** The filters of a search in a row to swipe through; a tap on one that is set takes it back or asks anew. */
@Composable
internal fun SearchFilters(
    query: SearchQuery,
    library: Library,
    onChange: (SearchQuery) -> Unit,
) {
    val labels = rememberLabels()
    val shared by library.hasSharedLibrary.collectAsStateWithLifecycle(false)
    val summaries by remember(library, query.scope) { library.places(query.scope) }.collectAsStateWithLifecycle(null)
    var asks by rememberSaveable { mutableStateOf<Asks?>(null) }
    val people by remember(library, query.scope) { library.people(query.scope) }.collectAsStateWithLifecycle(null)
    val chosen = people?.all.orEmpty().filter { it.person.id in query.subject.people }
    val place = query.subject.place?.let { id -> summaries?.firstOrNull { it.id == id } }

    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp),
        Arrangement.spacedBy(8.dp),
        Alignment.CenterVertically,
    ) {
        if (shared || query.scope != Scope.ALL) {
            // Places and people differ between the libraries, so chosen ones do not carry over.
            Toggles(
                listOf(
                    Choice(Scope.PERSONAL, stringResource(R.string.scope_personal)) to R.drawable.lucide_user,
                    Choice(Scope.SHARED, stringResource(R.string.scope_shared)) to R.drawable.lucide_users,
                ),
                query.scope,
            ) { onChange(query.copy(scope = it ?: Scope.ALL, subject = Subject.ANY)) }
        }
        Toggles(
            listOf(
                Choice(Kind.IMAGE, stringResource(R.string.search_kind_image)) to R.drawable.lucide_image,
                Choice(Kind.VIDEO, stringResource(R.string.search_kind_video)) to R.drawable.lucide_video,
            ),
            query.kind,
        ) { onChange(query.copy(kind = it)) }
        Filter(stringResource(R.string.search_favourites), R.drawable.lucide_heart, query.favourites) {
            onChange(query.copy(favourites = !query.favourites))
        }
        Filter(stringResource(R.string.search_archived), R.drawable.lucide_archive, query.archived) {
            onChange(query.copy(archived = !query.archived))
        }
        Filter(
            chosen
                .map { it.person.label() }
                .ifEmpty { listOf(stringResource(R.string.search_people)) }
                .let(labels::list),
            R.drawable.lucide_user,
            query.subject.people.isNotEmpty(),
        ) { asks = Asks.PEOPLE }
        Filter(
            place?.place?.city ?: stringResource(R.string.search_place),
            R.drawable.lucide_map_pin,
            query.subject.place != null,
        ) { asks = Asks.PLACE }
        Filter(
            datesText(query.from, query.to, labels),
            R.drawable.lucide_calendar,
            query.from != null || query.to != null,
        ) {
            asks = Asks.DATES
        }
        if (query != SearchQuery(query.text, query.scope)) {
            TextButton({ onChange(SearchQuery(query.text, query.scope)) }) {
                Text(stringResource(R.string.search_clear_filters))
            }
        }
    }

    when (asks) {
        Asks.PEOPLE -> {
            people?.let { read ->
                PeopleSheet(
                    read.all,
                    // One who is gone could not be taken out.
                    chosen.map { it.person.id },
                    marksShared = shared && query.scope == Scope.ALL,
                    labels,
                    onChoose = { onChange(query.copy(subject = query.subject.copy(people = it))) },
                    onDismiss = { asks = null },
                )
            }
        }

        Asks.PLACE -> {
            PlaceSheet(
                summaries.orEmpty().map { Choice(it.id, labels.place(it.place)) },
                query.subject.place,
                onChoose = { onChange(query.copy(subject = query.subject.copy(place = it))) },
                onDismiss = { asks = null },
            )
        }

        Asks.DATES -> {
            DatesDialog(
                query,
                labels,
                onChoose = { from, to -> onChange(query.copy(from = from, to = to)) },
                onDismiss = { asks = null },
            )
        }

        null -> {}
    }
}

/** Filters of which one at most is set; a tap on that one leaves none. */
@Composable
private fun <T> Toggles(
    choices: List<Pair<Choice<T>, Int>>,
    current: T?,
    onChange: (T?) -> Unit,
) {
    choices.forEach { (choice, icon) ->
        val chosen = choice.value == current
        Filter(choice.label, icon, chosen) { onChange(if (chosen) null else choice.value) }
    }
}

@Composable
private fun Filter(
    label: String,
    @DrawableRes icon: Int,
    isSet: Boolean,
    onClick: () -> Unit,
) {
    FilterChip(
        isSet,
        onClick,
        label = { Text(label) },
        leadingIcon = { EleaIcon(icon, null, size = FilterChipDefaults.IconSize) },
        colors =
            FilterChipDefaults.filterChipColors(
                iconColor = MaterialTheme.colorScheme.onSurfaceVariant,
                selectedContainerColor = MaterialTheme.colorScheme.primary,
                selectedLabelColor = MaterialTheme.colorScheme.onPrimary,
                selectedLeadingIconColor = MaterialTheme.colorScheme.onPrimary,
            ),
    )
}

/** The text of a range of days, either end of which may be open. */
@Composable
private fun datesText(
    first: LocalDate?,
    last: LocalDate?,
    labels: Labels,
): String {
    val from = first?.let(labels::shortDay)
    val to = last?.let(labels::shortDay)
    return when {
        from != null && from == to -> from
        from != null && to != null -> stringResource(R.string.search_dates_range, from, to)
        from != null -> stringResource(R.string.search_dates_from, from)
        to != null -> stringResource(R.string.search_dates_to, to)
        else -> stringResource(R.string.search_dates)
    }
}

/** Asks for one of the [places], or for any. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PlaceSheet(
    places: List<Choice<Long>>,
    current: Long?,
    onChoose: (Long?) -> Unit,
    onDismiss: () -> Unit,
) {
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val field = rememberTextFieldState()
    val text = field.text.trim()
    val shown = places.filter { it.label.contains(text, ignoreCase = true) }
    val choose = { place: Long? ->
        onChoose(place)
        scope.launch { sheet.hide() }.invokeOnCompletion { onDismiss() }
        Unit
    }
    ModalBottomSheet(onDismiss, sheetState = sheet, containerColor = MaterialTheme.colorScheme.surfaceContainer) {
        Text(
            stringResource(R.string.search_place),
            Modifier.padding(horizontal = 24.dp).semantics { heading() },
            style = MaterialTheme.typography.titleLarge,
        )
        OutlinedTextField(
            field,
            Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 12.dp),
            label = { Text(stringResource(R.string.search_place_filter)) },
            leadingIcon = { EleaIcon(R.drawable.lucide_search, null) },
            lineLimits = TextFieldLineLimits.SingleLine,
        )
        LazyColumn(Modifier.weight(1f, fill = false).selectableGroup()) {
            if (text.isEmpty()) {
                item { PlaceRow(stringResource(R.string.search_place_any), current == null) { choose(null) } }
            }
            items(shown, key = { it.value }) { PlaceRow(it.label, it.value == current) { choose(it.value) } }
            if (shown.isEmpty()) {
                item {
                    Text(
                        stringResource(R.string.search_place_empty),
                        Modifier.padding(horizontal = 24.dp, vertical = 16.dp),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyLarge,
                    )
                }
            }
        }
    }
}

@Composable
private fun PlaceRow(
    label: String,
    chosen: Boolean,
    onClick: () -> Unit,
) = ListItem(
    headlineContent = { Text(label) },
    Modifier.selectable(chosen, role = Role.RadioButton, onClick = onClick).padding(horizontal = 8.dp),
    leadingContent = { RadioButton(chosen, onClick = null) },
    colors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
)

/** Below this the calendar does not fit into a dialog, but fields for the days do. */
private val LowWindow = 560.dp

/** Asks for the first and the last day; without a last one the range is open. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DatesDialog(
    query: SearchQuery,
    labels: Labels,
    onChoose: (LocalDate?, LocalDate?) -> Unit,
    onDismiss: () -> Unit,
) {
    val height =
        with(LocalDensity.current) {
            LocalWindowInfo.current.containerSize.height
                .toDp()
        }
    val state =
        rememberDateRangePickerState(
            initialSelectedStartDateMillis = query.from?.toMillis(),
            initialSelectedEndDateMillis = query.to?.toMillis(),
            initialDisplayMode = if (height < LowWindow) DisplayMode.Input else DisplayMode.Picker,
        )
    val from = state.selectedStartDateMillis?.toDay()
    val to = state.selectedEndDateMillis?.toDay()
    val choose = { first: LocalDate?, last: LocalDate? ->
        onChoose(first, last)
        onDismiss()
    }
    DatePickerDialog(
        onDismiss,
        confirmButton = {
            TextButton({ choose(from, to) }, enabled = from != null) {
                Text(stringResource(R.string.search_dates_apply))
            }
        },
        dismissButton = {
            Row {
                if (query.from != null || query.to != null) {
                    TextButton({ choose(null, null) }) { Text(stringResource(R.string.search_dates_any)) }
                }
                TextButton(onDismiss) { Text(stringResource(R.string.cancel)) }
            }
        },
    ) {
        Column(Modifier.weight(1f, fill = false)) {
            DateRangePicker(
                state,
                title = null,
                // Material's own breaks between single letters when the text is large.
                headline = {
                    Text(
                        datesText(from, to, labels),
                        Modifier.padding(start = 24.dp, top = 16.dp, end = 12.dp, bottom = 12.dp),
                        style = MaterialTheme.typography.titleLarge,
                    )
                },
            )
        }
    }
}

// The date picker counts days in UTC.
private fun LocalDate.toMillis(): Long = atStartOfDay().toInstant(ZoneOffset.UTC).toEpochMilli()

private fun Long.toDay(): LocalDate = LocalDate.ofEpochDay(Math.floorDiv(this, 86_400_000L))
