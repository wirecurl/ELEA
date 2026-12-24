package elea.android.ui.people

import androidx.annotation.StringRes
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.calculateEndPadding
import androidx.compose.foundation.layout.calculateStartPadding
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridItemSpanScope
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyGridState
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.PeopleReviewRoute
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Page
import elea.android.ui.components.PageScroll
import elea.android.ui.components.ScopeChips
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.Absence
import elea.android.ui.photos.Empty
import elea.android.ui.photos.Labels
import elea.android.ui.photos.Messages
import elea.android.ui.photos.Refreshing
import elea.android.ui.photos.Statement
import elea.android.ui.photos.StatusPill
import elea.android.ui.photos.rememberLabels
import elea.core.ApiException
import elea.store.Library
import elea.store.People
import elea.store.PersonSummary
import elea.store.Scope
import elea.store.SyncStatus
import kotlinx.coroutines.launch

/** What the page says in place of people. */
internal enum class NoPeople {
    /** Not everything has arrived on this phone, or the server has not said yet whether it looks for faces. */
    UNKNOWN,
    OFF,
    NONE,
}

/** Why there is nobody to show; null when there is somebody. */
internal val People.absence: NoPeople?
    get() =
        when {
            all.isNotEmpty() -> null
            !complete || findsFaces == null -> NoPeople.UNKNOWN
            findsFaces == false -> NoPeople.OFF
            else -> NoPeople.NONE
        }

private val NoneYet =
    Absence(R.drawable.lucide_user_round_search, R.string.people_empty_title, R.string.people_empty_text)
private val FacesOff = Absence(R.drawable.lucide_user_x, R.string.people_off_title, R.string.people_off_text)

/** The people in the photos and videos, those with a name first. */
@Composable
internal fun PeoplePage(
    library: Library,
    nav: Nav,
) {
    var scope by rememberSaveable { mutableStateOf(Scope.ALL) }
    var showsHidden by rememberSaveable { mutableStateOf(false) }
    val shared by library.hasSharedLibrary.collectAsStateWithLifecycle(false)
    val people by remember(library, scope) { library.people(scope) }.collectAsStateWithLifecycle(null)
    val status by library.status.collectAsStateWithLifecycle()
    val edits = rememberPeopleEdits(library)
    val messages = remember { SnackbarHostState() }
    val grid = rememberLazyGridState()
    val empty = rememberScrollState()
    val labels = rememberLabels()
    val work = rememberCoroutineScope()

    // How many questions the server has, which only it knows.
    var questions by remember(scope) { mutableIntStateOf(0) }
    val ask =
        suspend {
            try {
                questions = library.askAboutPeople(scope)
            } catch (_: ApiException) {
                // The status says when the server is out of reach, and the people are here without it.
            }
        }
    // Whatever changes the people, here or on the server, can answer a question or raise one.
    val known = people?.all
    LaunchedEffect(library, scope, known, status.problem, status.waiting == 0) { if (known != null) ask() }
    val refresh =
        suspend {
            library.refresh()
            ask()
        }

    val shown = people
    val absence = shown?.absence
    Page(
        stringResource(R.string.people),
        remember(absence) { if (absence == null) grid.pageScroll() else PageScroll { empty.value } },
        onBack = nav::back,
        actions = {
            if (shown?.all?.any { it.person.isHidden } == true) {
                IconToggleButton(showsHidden, { showsHidden = it }) {
                    val icon = if (showsHidden) R.drawable.lucide_eye else R.drawable.lucide_eye_off
                    EleaIcon(icon, stringResource(R.string.people_show_hidden))
                }
            }
        },
        header = { if (shared || scope != Scope.ALL) ScopeChips(scope) { scope = it } },
    ) { covered ->
        Box(Modifier.fillMaxSize()) {
            Refreshing(refresh, covered) {
                when (absence) {
                    null -> {
                        // Reading the store takes less than the page takes to come in; a spinner would only flash.
                        if (shown != null) {
                            PeopleGrid(
                                remember(shown) { PeopleGroups(shown.all) },
                                showsHidden,
                                marksShared = shared && scope == Scope.ALL,
                                questions,
                                edits,
                                online = status.problem == null,
                                grid,
                                labels,
                                covered,
                                onReview = { nav.open(PeopleReviewRoute(scope.key)) },
                                onOpen = nav::openPerson,
                            )
                        }
                    }

                    NoPeople.UNKNOWN -> {
                        if (status.problem != null) {
                            Empty(NoneYet, status.copy(complete = false), empty, covered) { work.launch { refresh() } }
                        } else {
                            Statement(null, R.string.people_loading_title, R.string.people_loading_text, empty, covered)
                        }
                    }

                    NoPeople.OFF -> {
                        Statement(FacesOff.icon, FacesOff.title, FacesOff.text, empty, covered)
                    }

                    NoPeople.NONE -> {
                        Statement(NoneYet.icon, NoneYet.title, NoneYet.text, empty, covered)
                    }
                }
            }
            val floats = Modifier.align(Alignment.BottomCenter).padding(covered)
            if (absence == null && shown != null) PeopleStatus(status, shown, labels, floats)
            Messages(library, messages, floats)
        }
    }
    PeopleOutcomes(edits, messages)
    PersonQuestions(library, edits)
}

/** Says over the people what keeps them from being up to date. */
@Composable
private fun PeopleStatus(
    status: SyncStatus,
    people: People,
    labels: Labels,
    modifier: Modifier,
) = StatusPill(status.copy(complete = people.complete), size = null, labels, modifier)

private val WholeLine: LazyGridItemSpanScope.() -> GridItemSpan =
    { GridItemSpan(maxLineSpan) }

@Composable
private fun PeopleGrid(
    groups: PeopleGroups,
    showsHidden: Boolean,
    marksShared: Boolean,
    questions: Int,
    edits: PeopleEdits,
    online: Boolean,
    state: LazyGridState,
    labels: Labels,
    contentPadding: PaddingValues,
    onReview: () -> Unit,
    onOpen: (String) -> Unit,
) {
    // The grid holds on to what is first: at the top, what comes before it would stay out of sight.
    // Between composition and layout, so that no frame shows it otherwise.
    DisposableEffect(state, groups, questions > 0) {
        if (state.firstVisibleItemIndex == 0) state.requestScrollToItem(0, state.firstVisibleItemScrollOffset)
        onDispose {}
    }
    val direction = LocalLayoutDirection.current
    // Large letters need fewer tiles in a line, or they break names apart.
    val tile = 104.dp * LocalDensity.current.fontScale.coerceIn(1f, 1.5f)
    LazyVerticalGrid(
        GridCells.Adaptive(tile),
        Modifier.fillMaxSize(),
        state,
        PaddingValues(
            start = contentPadding.calculateStartPadding(direction) + 16.dp,
            top = contentPadding.calculateTopPadding(),
            end = contentPadding.calculateEndPadding(direction) + 16.dp,
            bottom = contentPadding.calculateBottomPadding(),
        ),
        verticalArrangement = Arrangement.spacedBy(12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        fun group(
            @StringRes title: Int,
            people: List<PersonSummary>,
            @StringRes text: Int? = null,
        ) = group(title, text, people) { PersonTile(it, marksShared, edits, online, labels, onOpen) }

        if (questions > 0) {
            item(span = WholeLine) {
                Row {
                    FilledTonalButton(onReview) {
                        EleaIcon(R.drawable.lucide_sparkles, null, Modifier.padding(end = 8.dp), size = 18.dp)
                        Text(labels.count(R.plurals.people_review, questions))
                    }
                }
            }
        }
        group(R.string.people_named, groups.named)
        group(R.string.people_unnamed, groups.unnamed, R.string.people_unnamed_text)
        if (showsHidden) {
            group(R.string.people_hidden, groups.hidden)
        } else if (groups.named.isEmpty() && groups.unnamed.isEmpty()) {
            item(span = WholeLine) {
                Text(
                    stringResource(R.string.people_all_hidden),
                    Modifier.padding(horizontal = 4.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyLarge,
                )
            }
        }
    }
}

private fun LazyGridScope.group(
    @StringRes title: Int,
    @StringRes text: Int?,
    people: List<PersonSummary>,
    tile: @Composable (PersonSummary) -> Unit,
) {
    if (people.isEmpty()) return
    item(title, WholeLine) {
        Column(Modifier.padding(start = 4.dp, top = 8.dp, end = 4.dp), Arrangement.spacedBy(4.dp)) {
            Text(
                stringResource(title),
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.titleLarge,
            )
            if (text != null) {
                Text(
                    stringResource(text),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodyMedium,
                )
            }
        }
    }
    items(people, key = { it.person.id }) { tile(it) }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun PersonTile(
    summary: PersonSummary,
    marksShared: Boolean,
    edits: PeopleEdits,
    online: Boolean,
    labels: Labels,
    onOpen: (String) -> Unit,
) {
    val person = summary.person
    var asks by remember { mutableStateOf(false) }
    Box {
        Column(
            Modifier
                .fillMaxWidth()
                .clip(MaterialTheme.shapes.large)
                .combinedClickable(
                    onLongClickLabel = stringResource(R.string.person_actions, person.label()),
                    onLongClick = { asks = true },
                    onClick = { onOpen(person.id) },
                ).padding(8.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            val name = person.name
            // The heading above them says that they have no name, but only once.
            val unnamed = person.label().takeIf { name == null }
            FaceImage(
                summary.face,
                Modifier
                    .fillMaxWidth()
                    .aspectRatio(1f)
                    .semantics { unnamed?.let { contentDescription = it } },
            )
            if (name != null) {
                Text(
                    name,
                    Modifier.padding(top = 8.dp),
                    maxLines = 2,
                    overflow = TextOverflow.Ellipsis,
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.titleSmall,
                )
            }
            Row(
                Modifier.padding(top = if (name == null) 8.dp else 0.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                val quiet = MaterialTheme.colorScheme.onSurfaceVariant
                if (marksShared && person.isShared) {
                    EleaIcon(R.drawable.lucide_users, stringResource(R.string.scope_shared), size = 14.dp, tint = quiet)
                }
                Text(
                    summary.count(labels),
                    color = quiet,
                    textAlign = TextAlign.Center,
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
        PersonMenu(asks, summary, edits, online, onDismiss = { asks = false }) { onOpen(person.id) }
    }
}
