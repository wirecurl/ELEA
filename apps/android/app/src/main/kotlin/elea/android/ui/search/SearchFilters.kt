package elea.android.ui.search

import androidx.annotation.DrawableRes
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DateRangePicker
import androidx.compose.material3.DisplayMode
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDateRangePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.collections.CollectionSheet
import elea.android.ui.collections.label
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoiceSheet
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.people.label
import elea.android.ui.photos.Labels
import elea.android.ui.photos.isCalled
import elea.android.ui.photos.rememberLabels
import elea.store.KeywordsMatch
import elea.store.Kind
import elea.store.LabelFilter
import elea.store.Library
import elea.store.Scope
import elea.store.SearchQuery
import elea.store.Subject
import java.time.LocalDate
import java.time.ZoneOffset

/** What a filter asks for in a place of its own. */
private enum class Asks { COLLECTION, PEOPLE, PLACE, DATES, LABELS }

/** The filters of a search in a row to swipe through; a tap on one that is set takes it back or asks anew. */
@Composable
internal fun SearchFilters(
    query: SearchQuery,
    library: Library,
    onChange: (SearchQuery) -> Unit,
) {
    val labels = rememberLabels()
    val shared by library.hasSharedLibrary.collectAsStateWithLifecycle(null)
    // Somebody who left the shared library could not take back what they chose of it.
    LaunchedEffect(shared, query) {
        if (shared == false && query.scope != Scope.ALL) {
            onChange(query.copy(scope = Scope.ALL, subject = query.subject.inAnyLibrary))
        }
    }
    val summaries by remember(library, query.scope) { library.places(query.scope) }.collectAsStateWithLifecycle(null)
    var asks by rememberSaveable { mutableStateOf<Asks?>(null) }
    val people by remember(library, query.scope) { library.people(query.scope) }.collectAsStateWithLifecycle(null)
    val chosen = people?.all.orEmpty().filter { it.person.id in query.subject.people }
    val knowsCollections by library.knowsCollections.collectAsStateWithLifecycle(false)
    val recognises by library.recognises.collectAsStateWithLifecycle(false)
    val collection = query.subject.collection
    val tellsLabels by library.tellsLabels.collectAsStateWithLifecycle(false)
    val filtersLabels = canFilterLabels(library)
    val asked = query.subject.labels
    val filter = { next: LabelFilter ->
        // How several match says nothing of one.
        val match = if (next.keywords.size > 1) next.match else KeywordsMatch.ALL
        onChange(query.copy(subject = query.subject.copy(labels = next.copy(match = match))))
    }
    val place = query.subject.place?.let { id -> summaries?.firstOrNull { it.id == id } }

    Row(
        Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp, vertical = 4.dp),
        Arrangement.spacedBy(8.dp),
        Alignment.CenterVertically,
    ) {
        Toggles(
            listOf(
                Choice(Kind.IMAGE, stringResource(R.string.search_kind_image)) to R.drawable.lucide_image,
                Choice(Kind.VIDEO, stringResource(R.string.search_kind_video)) to R.drawable.lucide_video,
            ),
            query.kind,
        ) { onChange(query.copy(kind = it)) }
        // A server that does not know them would refuse the search.
        if (knowsCollections || collection != null) {
            Filter(
                stringResource(collection?.label ?: R.string.collection),
                R.drawable.lucide_gallery_vertical_end,
                collection != null,
            ) { asks = Asks.COLLECTION }
        }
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
            place?.place?.let(labels::city) ?: stringResource(R.string.search_place),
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
        if (shared == true) {
            Toggles(
                listOf(
                    Choice(Scope.PERSONAL, stringResource(R.string.scope_personal)) to R.drawable.lucide_user,
                    Choice(Scope.SHARED, stringResource(R.string.scope_shared)) to R.drawable.lucide_users,
                ),
                query.scope,
            ) { onChange(query.copy(scope = it ?: Scope.ALL, subject = query.subject.inAnyLibrary)) }
        }
        asked.starsText(labels)?.let {
            Filter(it, R.drawable.lucide_star, isSet = true) { filter(asked.copy(stars = null, unrated = false)) }
        }
        asked.keywordsText(labels)?.let {
            Filter(it, R.drawable.lucide_tags, isSet = true) { filter(asked.copy(keywords = emptyList())) }
        }
        if (tellsLabels && filtersLabels) {
            IconAction(R.drawable.lucide_list_filter_plus, stringResource(R.string.search_more_filters)) {
                asks = Asks.LABELS
            }
        }
        if (query != SearchQuery(query.text)) {
            IconAction(R.drawable.lucide_x, stringResource(R.string.search_clear_filters)) {
                onChange(SearchQuery(query.text))
            }
        }
    }

    when (asks) {
        Asks.COLLECTION -> {
            CollectionSheet(
                recognises,
                collection,
                onChoose = { onChange(query.copy(subject = query.subject.copy(collection = it))) },
                onDismiss = { asks = null },
            )
        }

        Asks.PEOPLE -> {
            people?.let { read ->
                PeopleSheet(
                    read.all,
                    // One who is gone could not be taken out.
                    chosen.map { it.person.id },
                    marksShared = shared == true && query.scope == Scope.ALL,
                    labels,
                    onChoose = { onChange(query.copy(subject = query.subject.copy(people = it))) },
                    onDismiss = { asks = null },
                )
            }
        }

        Asks.PLACE -> {
            val places = remember(summaries) { summaries.orEmpty().associate { it.id to it.place } }
            ChoiceSheet(
                stringResource(R.string.search_place),
                stringResource(R.string.search_place_filter),
                stringResource(R.string.search_place_empty),
                places.map { (id, place) -> Choice(id, labels.place(place)) },
                query.subject.place,
                none = stringResource(R.string.search_place_any),
                onChoose = { onChange(query.copy(subject = query.subject.copy(place = it))) },
                onDismiss = { asks = null },
                matches = { choice, text -> places[choice.value]?.isCalled(text) == true },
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

        Asks.LABELS -> {
            LabelsSheet(asked, library, labels, filter, onDismiss = { asks = null })
        }

        null -> {}
    }
}

/** What still holds in another library: places and people differ between them, collections and labels do not. */
private val Subject.inAnyLibrary: Subject get() = Subject(collection = collection, labels = labels)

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
