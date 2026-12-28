package elea.android.ui.albums

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.viewmodel.compose.viewModel
import elea.android.R
import elea.android.ui.collections.CollectionSheet
import elea.android.ui.collections.label
import elea.android.ui.components.Choice
import elea.android.ui.components.ChoicesSheet
import elea.android.ui.components.ChoicesTexts
import elea.android.ui.components.DayDialog
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.GroupRow
import elea.android.ui.components.IconAction
import elea.android.ui.components.announced
import elea.android.ui.components.isLabelled
import elea.android.ui.household.Asked
import elea.android.ui.people.FaceImage
import elea.android.ui.people.label
import elea.android.ui.photos.Labels
import elea.android.ui.photos.isCalled
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.viewer.cameraName
import elea.android.ui.search.KeywordsMatchSection
import elea.android.ui.search.StarsFilter
import elea.android.ui.search.canFilterLabels
import elea.store.AlbumRule
import elea.store.Criterion
import elea.store.KeywordsMatch
import elea.store.Kind
import elea.store.Library
import elea.store.PeopleMatch
import elea.store.PersonSummary
import elea.store.PhotoCollection
import elea.store.PlaceSummary
import elea.store.RuleCamera
import elea.store.Scope
import elea.store.SpanUnit
import elea.store.isSameKeyword
import java.time.LocalDate

/** The criteria of a smart album, the usual ones first and the rest on demand unless one of them is set. */
@Composable
internal fun ColumnScope.CriteriaFields(
    albums: Albums,
    model: SmartAlbumModel,
) {
    val library = albums.library
    val rule = model.rule
    val unreadable = model.initial.unreadable
    val labels = rememberLabels()
    val people by remember(library) { library.people(Scope.ALL) }.collectAsStateWithLifecycle(null)
    val places by remember(library) { library.places(Scope.ALL) }.collectAsStateWithLifecycle(emptyList())
    val hasShared by library.hasSharedLibrary.collectAsStateWithLifecycle(false)
    val knowsCollections by library.knowsCollections.collectAsStateWithLifecycle(false)
    val recognises by library.recognises.collectAsStateWithLifecycle(false)
    val tellsLabels by library.tellsLabels.collectAsStateWithLifecycle(false)
    val filtersLabels = canFilterLabels(library)
    val everyone = people?.all.orEmpty()

    Rows {
        PeopleRow(
            Criterion.PEOPLE,
            unreadable,
            everyone,
            rule.people,
            labels,
            allCount = rule.peopleMatch == PeopleMatch.ALL,
        ) { model.rule = rule.copy(people = it) }
        PlacesRow(Criterion.PLACES, unreadable, places, rule.places, labels) {
            model.rule = rule.copy(places = it)
        }
    }
    if (rule.people.size > 1 && Criterion.PEOPLE !in unreadable) {
        Section(R.string.smart_people_match) {
            Chips(
                listOf(
                    Choice(PeopleMatch.ALL, stringResource(R.string.smart_people_match_all)),
                    Choice(PeopleMatch.ANY, stringResource(R.string.smart_people_match_any)),
                ),
                rule.peopleMatch,
            ) { model.rule = rule.copy(peopleMatch = it) }
        }
    }
    Section(R.string.smart_time, isReadable = Criterion.TIME !in unreadable) {
        TimeFields(model.time, model.hasTried, labels) { model.time = it }
    }
    Section(R.string.smart_kind, isReadable = Criterion.KIND !in unreadable) {
        KindChips(rule, canChooseFavourites = Criterion.FAVOURITES !in unreadable) { model.rule = it }
    }
    if (hasShared || rule.scope != Scope.ALL) {
        Section(R.string.smart_scope, isReadable = Criterion.SCOPE !in unreadable) {
            Chips(
                listOf(
                    Choice(Scope.ALL, stringResource(R.string.scope_all)),
                    Choice(Scope.PERSONAL, stringResource(R.string.scope_personal)),
                    Choice(Scope.SHARED, stringResource(R.string.scope_shared)),
                ),
                rule.scope,
            ) { model.rule = rule.copy(scope = it) }
        }
    }
    var showsAll by rememberSaveable { mutableStateOf(MORE.any { it in unreadable } || setsMore(model.initial.rule)) }
    if (!showsAll) {
        Rows {
            GroupRow(stringResource(R.string.smart_more), icon = R.drawable.lucide_plus, leadsOn = false) {
                showsAll = true
            }
        }
        return
    }
    val names = viewModel(key = "cameras") { Asked(library.albumRules::cameras) }
    val users = viewModel(key = "users") { Asked(library.household::users) }
    LaunchedEffect(names, users) {
        names.load()
        users.load()
    }
    if (tellsLabels || rule.rating != null || Criterion.RATING in unreadable) {
        Section(R.string.smart_rating, isReadable = Criterion.RATING !in unreadable) {
            StarsFilter(rule.rating, rule.unrated, filtersLabels, labels) { stars, unrated ->
                model.rule = rule.copy(rating = stars, unrated = unrated)
            }
        }
    }
    if (tellsLabels || rule.keywords.isNotEmpty() || Criterion.KEYWORDS in unreadable) {
        Rows {
            KeywordsRow(unreadable, library, rule.keywords, rule.keywordsMatch, AlbumRule.MAX_ENTRIES, labels) {
                model.rule = rule.copy(keywords = it)
            }
        }
        val canMatchAll = filtersLabels || rule.keywordsMatch == KeywordsMatch.ALL
        if (rule.keywords.size > 1 && canMatchAll && Criterion.KEYWORDS !in unreadable) {
            KeywordsMatchSection(rule.keywordsMatch) { model.rule = rule.copy(keywordsMatch = it) }
        }
    }
    Rows {
        if (knowsCollections || rule.collection != null || Criterion.COLLECTION in unreadable) {
            CollectionRow(unreadable, rule.collection, recognises) { model.rule = rule.copy(collection = it) }
        }
        CamerasRow(unreadable, names, rule.cameras, labels) { model.rule = rule.copy(cameras = it) }
        ChoicesRow(
            Criterion.CONTRIBUTORS,
            unreadable,
            stringResource(R.string.smart_contributors),
            any = stringResource(R.string.smart_contributors_any),
            find = stringResource(R.string.person_find),
            empty = stringResource(R.string.person_none_found),
            none = stringResource(R.string.household_offline),
            choices = remember(users.value) { users.value.orEmpty().map { Choice(it.id, it.name) } },
            chosen = rule.contributors,
            labels,
        ) { model.rule = rule.copy(contributors = it) }
        AlbumsRow(unreadable, albums, rule.albums, labels) { model.rule = rule.copy(albums = it) }
        PeopleRow(Criterion.WITHOUT_PEOPLE, unreadable, everyone, rule.withoutPeople, labels) {
            model.rule = rule.copy(withoutPeople = it)
        }
        PlacesRow(Criterion.WITHOUT_PLACES, unreadable, places, rule.withoutPlaces, labels) {
            model.rule = rule.copy(withoutPlaces = it)
        }
    }
    Text(
        stringResource(R.string.smart_without_text),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyMedium,
    )
}

/** What the form keeps to itself until somebody asks for it. */
private val MORE =
    listOf(
        Criterion.COLLECTION,
        Criterion.RATING,
        Criterion.KEYWORDS,
        Criterion.CAMERAS,
        Criterion.CONTRIBUTORS,
        Criterion.ALBUMS,
        Criterion.WITHOUT_PEOPLE,
        Criterion.WITHOUT_PLACES,
    )

private fun setsMore(rule: AlbumRule): Boolean =
    rule.collection != null || rule.rating != null || rule.unrated ||
        listOf(
            rule.keywords,
            rule.cameras,
            rule.contributors,
            rule.albums,
            rule.withoutPeople,
            rule.withoutPlaces,
        ).any { it.isNotEmpty() }

@Composable
private fun Rows(content: @Composable ColumnScope.() -> Unit) =
    Column(Modifier.clip(MaterialTheme.shapes.extraLarge), Arrangement.spacedBy(2.dp), content = content)

/** A criterion that is chosen in place, or what stands for one this app cannot read. */
@Composable
internal fun Section(
    title: Int,
    isReadable: Boolean = true,
    content: @Composable ColumnScope.() -> Unit,
) {
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp)) {
        Text(
            stringResource(title),
            Modifier.semantics { heading() },
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.titleSmall,
        )
        if (isReadable) {
            content()
        } else {
            Text(stringResource(R.string.smart_unreadable), style = MaterialTheme.typography.bodyMedium)
        }
    }
}

/** One of [choices], all in sight. */
@Composable
internal fun <T> Chips(
    choices: List<Choice<T>>,
    current: T,
    onChoose: (T) -> Unit,
) {
    val focus = LocalFocusManager.current
    FlowRow(Modifier.selectableGroup(), Arrangement.spacedBy(8.dp)) {
        choices.forEach {
            FilterChip(
                it.value == current,
                {
                    // The keyboard would cover what comes with the choice.
                    focus.clearFocus()
                    onChoose(it.value)
                },
                label = { Text(it.label) },
            )
        }
    }
}

/** Photos or videos, of which a tap on the chosen one leaves both, and favourites. */
@Composable
private fun KindChips(
    rule: AlbumRule,
    canChooseFavourites: Boolean,
    onChange: (AlbumRule) -> Unit,
) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        listOf(Kind.IMAGE to R.string.search_kind_image, Kind.VIDEO to R.string.search_kind_video)
            .forEach { (kind, label) ->
                val isChosen = rule.kind == kind
                FilterChip(
                    isChosen,
                    { onChange(rule.copy(kind = kind.takeUnless { isChosen })) },
                    label = { Text(stringResource(label)) },
                )
            }
        FilterChip(
            rule.favourites,
            { onChange(rule.copy(favourites = !rule.favourites)) },
            label = { Text(stringResource(R.string.search_favourites)) },
            enabled = canChooseFavourites,
        )
    }
}

@Composable
private fun TimeFields(
    time: TimeDraft,
    hasTried: Boolean,
    labels: Labels,
    onChange: (TimeDraft) -> Unit,
) {
    Chips(
        listOf(
            Choice(TimeMode.ANY, stringResource(R.string.smart_time_any)),
            Choice(TimeMode.YEAR, stringResource(R.string.smart_time_year)),
            Choice(TimeMode.DATES, stringResource(R.string.smart_time_dates)),
            Choice(TimeMode.LAST, stringResource(R.string.smart_time_last)),
        ),
        time.mode,
    ) { onChange(time.copy(mode = it)) }
    val problem = if (hasTried) time.problem?.let { problemText(it) } else null
    when (time.mode) {
        TimeMode.ANY -> {}

        TimeMode.YEAR -> {
            NumberField(R.string.smart_year, time.year, problem) { onChange(time.copy(year = it)) }
        }

        TimeMode.DATES -> {
            Day(
                time.from,
                R.string.smart_first_day,
                R.string.smart_first_day_pick,
                R.string.smart_first_day_clear,
                labels,
            ) { onChange(time.copy(from = it)) }
            Day(
                time.to,
                R.string.smart_last_day,
                R.string.smart_last_day_pick,
                R.string.smart_last_day_clear,
                labels,
            ) { onChange(time.copy(to = it)) }
            problem?.let {
                Text(
                    it,
                    Modifier.announced(),
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }

        TimeMode.LAST -> {
            NumberField(R.string.smart_count, time.count, problem) { onChange(time.copy(count = it)) }
            Chips(
                listOf(
                    Choice(SpanUnit.DAYS, stringResource(R.string.smart_unit_days)),
                    Choice(SpanUnit.MONTHS, stringResource(R.string.smart_unit_months)),
                ),
                time.unit,
            ) { onChange(time.copy(unit = it)) }
        }
    }
}

@Composable
private fun problemText(problem: TimeProblem): String =
    when (problem) {
        TimeProblem.YEAR -> {
            stringResource(R.string.smart_year_invalid, AlbumRule.YEARS.first, AlbumRule.YEARS.last)
        }

        TimeProblem.NO_DAY -> {
            stringResource(R.string.smart_dates_missing)
        }

        TimeProblem.ORDER -> {
            stringResource(R.string.smart_dates_order)
        }

        TimeProblem.COUNT -> {
            stringResource(R.string.smart_count_invalid, AlbumRule.COUNTS.last)
        }
    }

@Composable
private fun NumberField(
    label: Int,
    value: String,
    problem: String?,
    onChange: (String) -> Unit,
) = OutlinedTextField(
    value,
    { onChange(digits(it)) },
    Modifier.fillMaxWidth(),
    label = { Text(stringResource(label)) },
    supportingText = problem?.let { { Text(it, Modifier.announced()) } },
    isError = problem != null,
    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Number, imeAction = ImeAction.Done),
    singleLine = true,
    shape = MaterialTheme.shapes.large,
)

/** One end of a period, which may stay open. */
@Composable
private fun Day(
    day: LocalDate?,
    label: Int,
    pick: Int,
    clear: Int,
    labels: Labels,
    onChange: (LocalDate?) -> Unit,
) {
    var picking by rememberSaveable { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        OutlinedButton({ picking = true }, Modifier.weight(1f).heightIn(min = 52.dp)) {
            EleaIcon(R.drawable.lucide_calendar, null, size = 20.dp)
            Text(
                day?.let { "${stringResource(label)}: ${labels.day(it)}" } ?: stringResource(pick),
                Modifier.padding(start = 10.dp),
            )
        }
        if (day != null) IconAction(R.drawable.lucide_x, stringResource(clear)) { onChange(null) }
    }
    if (picking) {
        val days =
            remember { LocalDate.of(AlbumRule.YEARS.first, 1, 1)..LocalDate.of(LocalDate.now().year + 1, 12, 31) }
        DayDialog(day, days, onChange, onDismiss = { picking = false })
    }
}

@Composable
private fun PeopleRow(
    criterion: Criterion,
    unreadable: Set<Criterion>,
    people: List<PersonSummary>,
    chosen: List<String>,
    labels: Labels,
    allCount: Boolean = true,
    onChoose: (List<String>) -> Unit,
) {
    val isWithout = criterion == Criterion.WITHOUT_PEOPLE
    val resources = LocalResources.current
    val choices =
        remember(people, chosen, labels, resources) {
            nameable(people, chosen, labels.sorting()).map {
                Choice(it.person.id, it.person.label(resources), labels.count(R.plurals.timeline_count, it.count))
            }
        }
    ChoicesRow(
        criterion,
        unreadable,
        stringResource(if (isWithout) R.string.smart_without_people else R.string.smart_people),
        any = stringResource(if (isWithout) R.string.smart_without_people_any else R.string.smart_people_any),
        find = stringResource(R.string.person_find),
        empty = stringResource(R.string.person_none_found),
        none = stringResource(R.string.smart_people_none),
        choices,
        chosen,
        labels,
        about = stringResource(R.string.smart_choose_people_text),
        leading = { id -> FaceImage(people.firstOrNull { it.person.id == id }?.face, Modifier.size(44.dp)) },
        allCount = allCount,
        onChoose = onChoose,
    )
}

@Composable
private fun PlacesRow(
    criterion: Criterion,
    unreadable: Set<Criterion>,
    places: List<PlaceSummary>,
    chosen: List<Long>,
    labels: Labels,
    onChoose: (List<Long>) -> Unit,
) {
    val isWithout = criterion == Criterion.WITHOUT_PLACES
    val byId = remember(places) { places.associate { it.id to it.place } }
    ChoicesRow(
        criterion,
        unreadable,
        stringResource(if (isWithout) R.string.smart_without_places else R.string.smart_places),
        any = stringResource(if (isWithout) R.string.smart_without_places_any else R.string.search_place_any),
        find = stringResource(R.string.search_place_filter),
        empty = stringResource(R.string.search_place_empty),
        none = stringResource(R.string.smart_places_none),
        choices = remember(byId, labels) { byId.map { (id, place) -> Choice(id, labels.place(place)) } },
        chosen,
        labels,
        matches = { choice, text -> byId[choice.value]?.isCalled(text) ?: choice.isLabelled(text) },
        allCount = isWithout,
        onChoose = onChoose,
    )
}

@Composable
private fun CollectionRow(
    unreadable: Set<Criterion>,
    chosen: PhotoCollection?,
    recognises: Boolean,
    onChoose: (PhotoCollection?) -> Unit,
) {
    val title = stringResource(R.string.collection)
    if (Criterion.COLLECTION in unreadable) {
        return GroupRow(title, summary = stringResource(R.string.smart_unreadable))
    }
    var choosing by rememberSaveable { mutableStateOf(false) }
    val focus = LocalFocusManager.current
    GroupRow(title, summary = stringResource(chosen?.label ?: R.string.collection_any)) {
        // Or the keyboard is back once the sheet has gone.
        focus.clearFocus()
        choosing = true
    }
    if (choosing) CollectionSheet(recognises, chosen, onChoose, onDismiss = { choosing = false })
}

/** Asks for up to [most] of the keywords photos have, and tells with [match] how many of them count. */
@Composable
internal fun KeywordsRow(
    unreadable: Set<Criterion>,
    library: Library,
    chosen: List<String>,
    match: KeywordsMatch,
    most: Int,
    labels: Labels,
    onChoose: (List<String>) -> Unit,
) {
    val used by remember(library) { library.keywords }.collectAsStateWithLifecycle(emptyList())
    ChoicesRow(
        Criterion.KEYWORDS,
        unreadable,
        stringResource(R.string.keywords),
        any = stringResource(R.string.smart_keywords_any),
        find = stringResource(R.string.smart_keywords_find),
        empty = stringResource(R.string.smart_keywords_empty),
        none = stringResource(R.string.smart_keywords_none),
        choices =
            remember(used, chosen) {
                // Those chosen as they are spelled there, also ones no photo has any more.
                val others = used.filter { name -> chosen.none { isSameKeyword(it, name) } }
                (chosen + others).map { Choice(it, it) }
            },
        chosen,
        labels,
        about = stringResource(R.string.keywords_choose_text),
        most = most,
        allCount = match == KeywordsMatch.ALL,
        onChoose = onChoose,
    )
}

@Composable
private fun CamerasRow(
    unreadable: Set<Criterion>,
    cameras: Asked<List<RuleCamera>>,
    chosen: List<RuleCamera>,
    labels: Labels,
    onChoose: (List<RuleCamera>) -> Unit,
) {
    // The names of its maker and model together, since the page keeps what is chosen as text.
    val byKey = remember(cameras.value, chosen) { (cameras.value.orEmpty() + chosen).associateBy(RuleCamera::toString) }
    ChoicesRow(
        Criterion.CAMERAS,
        unreadable,
        stringResource(R.string.smart_cameras),
        any = stringResource(R.string.smart_cameras_any),
        find = stringResource(R.string.smart_cameras_find),
        empty = stringResource(R.string.smart_cameras_empty),
        none =
            stringResource(
                if (cameras.failure == null) R.string.smart_cameras_none else R.string.household_offline,
            ),
        choices =
            remember(byKey) {
                byKey.map { (key, camera) -> Choice(key, cameraName(camera.make, camera.model) ?: camera.model) }
            },
        chosen = chosen.map(RuleCamera::toString),
        labels,
    ) { keys -> onChoose(keys.mapNotNull(byKey::get)) }
}

@Composable
private fun AlbumsRow(
    unreadable: Set<Criterion>,
    albums: Albums,
    chosen: List<String>,
    labels: Labels,
    onChoose: (List<String>) -> Unit,
) {
    val all by albums.all.collectAsStateWithLifecycle()
    ChoicesRow(
        Criterion.ALBUMS,
        unreadable,
        stringResource(R.string.smart_albums),
        any = stringResource(R.string.smart_albums_any),
        find = stringResource(R.string.smart_albums_find),
        empty = stringResource(R.string.smart_albums_empty),
        none = stringResource(R.string.smart_albums_none),
        choices =
            remember(all, labels) {
                all.orEmpty().filterNot { it.isSmart }.map {
                    Choice(it.id, it.name, labels.count(R.plurals.timeline_count, it.count))
                }
            },
        chosen,
        labels,
        onChoose = onChoose,
    )
}

/** Tells what is [chosen] of a criterion, all of it if [allCount], or [any], and asks for others on a tap. */
@Composable
private fun <T : Any> ChoicesRow(
    criterion: Criterion,
    unreadable: Set<Criterion>,
    title: String,
    any: String,
    find: String,
    empty: String,
    none: String,
    choices: List<Choice<T>>,
    chosen: List<T>,
    labels: Labels,
    about: String = stringResource(R.string.smart_choose_text),
    most: Int = AlbumRule.MAX_ENTRIES,
    matches: (Choice<T>, String) -> Boolean = Choice<T>::isLabelled,
    leading: (@Composable (T) -> Unit)? = null,
    allCount: Boolean = false,
    onChoose: (List<T>) -> Unit,
) {
    if (criterion in unreadable) return GroupRow(title, summary = stringResource(R.string.smart_unreadable))
    var choosing by rememberSaveable { mutableStateOf(false) }
    val unknown = stringResource(R.string.smart_entry_unknown)
    // One that is no longer there to choose can still be taken out.
    val all =
        remember(choices, chosen, unknown) {
            val there = choices.mapTo(HashSet()) { it.value }
            choices + chosen.filterNot(there::contains).map { Choice(it, unknown) }
        }
    val names = chosen.map { value -> all.first { it.value == value }.label }
    val focus = LocalFocusManager.current
    val summary = if (allCount) labels.list(names) else labels.choice(names)
    GroupRow(title, summary = if (names.isEmpty()) any else summary) {
        // Or the keyboard is back once the sheet has gone.
        focus.clearFocus()
        choosing = true
    }
    if (choosing) {
        ChoicesSheet(
            ChoicesTexts(
                title = title,
                about = about,
                full = stringResource(R.string.smart_choose_most, labels.number(most)),
                none = none,
                field = find,
                empty = empty,
                confirm = stringResource(R.string.done),
            ),
            remember(all) { { _ -> all } },
            chosen,
            most,
            onChoose,
            onDismiss = { choosing = false },
            matches,
            leading,
        )
    }
}
