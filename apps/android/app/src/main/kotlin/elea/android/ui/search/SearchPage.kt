package elea.android.ui.search

import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.foundation.ScrollState
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.maxLengthReject
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.SearchBarDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusDirection
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.InputMode
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.LocalInputModeManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.SearchAsAlbumRoute
import elea.android.ui.SearchRoute
import elea.android.ui.albums.rule
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.GroupRow
import elea.android.ui.components.IconAction
import elea.android.ui.components.RowGroup
import elea.android.ui.photos.Notice
import elea.android.ui.photos.PhotosPage
import elea.android.ui.photos.Statement
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.rememberPhotosState
import elea.store.PictureSearch
import elea.store.SearchQuery
import kotlinx.coroutines.flow.filter
import kotlinx.coroutines.launch

/** How many photos before the last one the next ones are asked for. */
private const val AHEAD = 60

/** The tab that finds photos and videos by what they show. [onCover] is as in the tab with all photos. */
@Composable
internal fun SearchTab(
    search: Search,
    nav: Nav,
    onCover: (Boolean) -> Unit,
) {
    val context = LocalContext.current.applicationContext
    val photos = retain(search) { FoundPhotos(context, search) }
    val results = search.results
    // Each search begins at the top. Its text is the same after the process ended, which a hash of it is not.
    val state = key(search.query.toString()) { rememberPhotosState() }
    val field = rememberTextFieldState(search.query.text)
    val focus = remember { FocusRequester() }
    val scope = rememberCoroutineScope()
    var editing by rememberSaveable { mutableStateOf(false) }

    val inputMode = LocalInputModeManager.current
    val focusManager = LocalFocusManager.current
    val leave = {
        editing = false
        // With a keyboard something always has the focus: cleared, it would come right back to the field.
        if (inputMode.inputMode == InputMode.Keyboard) focusManager.moveFocus(FocusDirection.Down)
    }
    val stop = {
        leave()
        field.setTextAndPlaceCursorAtEnd(search.query.text)
    }
    val ask = { next: SearchQuery ->
        val wanted = next.text.trim()
        field.setTextAndPlaceCursorAtEnd(wanted)
        search.ask(next.copy(text = wanted))
        if (wanted.isNotEmpty()) scope.launch { search.library.rememberSearch(wanted) }
    }
    val submit = { text: String ->
        leave()
        ask(search.query.copy(text = text))
    }
    // A filter chosen while a text is being typed goes with that text, and shows at once what it finds.
    val filter = { next: SearchQuery ->
        if (editing) {
            editing = false
            ask(next.copy(text = field.text.toString()))
        } else {
            search.ask(next)
        }
    }
    BackHandler(enabled = editing) { stop() }

    val cover by rememberUpdatedState(onCover)
    LaunchedEffect(state) { snapshotFlow { state.coversTabBar }.collect { cover(it) } }
    DisposableEffect(Unit) { onDispose { cover(false) } }
    LaunchedEffect(Unit) { if (editing) focus.requestFocus() }
    LaunchedEffect(nav, state) {
        nav.reselected.filter { it == SearchRoute }.collect {
            editing = true
            focus.requestFocus()
            state.grid.scrollToTop()
        }
    }
    LaunchedEffect(state, results) {
        snapshotFlow {
            val left =
                results.found
                    ?.timeline
                    ?.size
                    ?.let { it - 1 - state.lastInView } ?: Int.MAX_VALUE
            left < AHEAD && results.hasMore && !results.loading
        }.collect { if (it) results.more() }
    }

    val standIn =
        when {
            editing || results.query == null -> StandIn.RECENT

            results.found == null && results.failure != null -> StandIn.FAILURE

            // Reading the store takes less than the page takes to come in; a word about it would only flash.
            results.found == null -> StandIn.LOADING.takeIf { search.query.text.isNotBlank() }

            results.found?.timeline?.size != 0 -> null

            results.loading || results.hasMore -> if (results.failure != null) StandIn.FAILURE else StandIn.LOADING

            results.found?.unknown != 0 -> StandIn.UNKNOWN

            else -> StandIn.NOTHING
        }
    // The photo that was open before the process ended may not come back.
    LaunchedEffect(state, standIn) { if (standIn != null && standIn != StandIn.LOADING) state.viewer.close() }

    PhotosPage(
        photos,
        stringResource(R.string.search),
        state,
        actions = {
            if (search.query.rule() != null) {
                IconAction(R.drawable.lucide_bookmark_plus, stringResource(R.string.smart_save_search)) {
                    nav.open(SearchAsAlbumRoute)
                }
            }
        },
        header = {
            Column(Modifier.windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))) {
                SearchField(field, editing, focus, onEdit = { editing = true }, submit) {
                    // While the text is still being typed only the field is cleared.
                    if (!editing) search.ask(search.query.copy(text = ""))
                }
                SearchFilters(search.query, search.library, onChange = filter)
                if (standIn == null) Count(results)
            }
        },
        instead =
            standIn?.let { it ->
                { covered ->
                    Instead(it, search, state.empty, covered, onSearch = submit, onFilter = filter)
                }
            },
        notice =
            when {
                results.failure != null -> Notice(results.failure.title, results::retry)
                results.loading && !state.grid.canScrollForward -> Notice(R.string.search_loading_more)
                else -> null
            },
        onRefresh = {
            search.library.refresh()
            results.reload()
        },
    )
}

/** What there is to see in place of photos. */
private enum class StandIn {
    RECENT,
    LOADING,
    FAILURE,

    /** All that was found has yet to arrive on this phone. */
    UNKNOWN,
    NOTHING,
}

@Composable
private fun Instead(
    what: StandIn,
    search: Search,
    scroll: ScrollState,
    contentPadding: PaddingValues,
    onSearch: (String) -> Unit,
    onFilter: (SearchQuery) -> Unit,
) {
    @Composable
    fun Say(
        icon: Int?,
        @StringRes title: Int,
        @StringRes text: Int,
        action: @Composable () -> Unit = {},
    ) = Statement(icon, title, text, scroll, contentPadding, action)

    when (what) {
        StandIn.RECENT -> {
            val recent by search.library.recentSearches.collectAsStateWithLifecycle(null)
            if (recent?.isEmpty() == true) {
                Say(R.drawable.lucide_search, R.string.search_start_title, R.string.search_start_text)
            } else {
                RecentSearches(recent.orEmpty(), search, scroll, contentPadding, onSearch)
            }
        }

        StandIn.LOADING -> {
            Say(null, R.string.search_loading_title, R.string.search_loading_text)
        }

        StandIn.FAILURE -> {
            val failure = search.results.failure
            Say(failure.icon, failure.title, failure.text) {
                OutlinedButton(search.results::retry) { Text(stringResource(R.string.try_again)) }
            }
        }

        StandIn.UNKNOWN -> {
            Say(R.drawable.lucide_cloud_off, R.string.search_unknown_title, R.string.search_unknown_text)
        }

        StandIn.NOTHING -> {
            val isByText = search.query.text.isNotBlank()
            val text = if (isByText) R.string.search_empty_text else R.string.search_empty_filters
            Say(R.drawable.lucide_search_x, R.string.search_empty_title, text) {
                if (search.query.isFiltered) {
                    OutlinedButton({ onFilter(search.query.unfiltered) }) {
                        Text(stringResource(R.string.search_clear_filters))
                    }
                }
            }
        }
    }
}

private val SearchFailure?.icon: Int
    get() =
        when (this) {
            SearchFailure.DISABLED -> R.drawable.lucide_search_slash
            SearchFailure.NOT_READY -> R.drawable.lucide_hourglass
            else -> R.drawable.lucide_cloud_off
        }

private val SearchFailure?.title: Int
    get() =
        when (this) {
            SearchFailure.OFFLINE -> R.string.sync_offline
            SearchFailure.DISABLED -> R.string.search_disabled_title
            SearchFailure.NOT_READY -> R.string.search_not_ready_title
            SearchFailure.UNAVAILABLE -> R.string.search_unavailable_title
            SearchFailure.TOO_OLD -> R.string.search_too_old_title
            SearchFailure.SERVER, null -> R.string.sync_server
        }

private val SearchFailure?.text: Int
    get() =
        when (this) {
            SearchFailure.OFFLINE -> R.string.search_offline_text
            SearchFailure.DISABLED -> R.string.search_disabled_text
            SearchFailure.NOT_READY -> R.string.search_not_ready_text
            SearchFailure.UNAVAILABLE -> R.string.search_unavailable_text
            SearchFailure.TOO_OLD -> R.string.search_too_old_text
            SearchFailure.SERVER, null -> R.string.sync_server_text
        }

/** The round ends of the field take its icons further in than those of a square one, as Material has it. */
private val IconInset = 4.dp

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SearchField(
    text: TextFieldState,
    editing: Boolean,
    focus: FocusRequester,
    onEdit: () -> Unit,
    onSearch: (String) -> Unit,
    onClear: () -> Unit,
) {
    val name = stringResource(R.string.search)
    val focusManager = LocalFocusManager.current
    var isFocused by remember { mutableStateOf(false) }
    LaunchedEffect(editing) { if (!editing && isFocused) focusManager.clearFocus() }
    val ground = MaterialTheme.colorScheme.surfaceContainerHigh
    TextField(
        text,
        Modifier
            .fillMaxWidth()
            .padding(horizontal = 16.dp)
            .focusRequester(focus)
            .onFocusChanged {
                isFocused = it.isFocused
                if (isFocused) onEdit()
            }.semantics { contentDescription = name },
        placeholder = {
            Text(stringResource(R.string.search_label), maxLines = 1, overflow = TextOverflow.Ellipsis)
        },
        leadingIcon = { EleaIcon(R.drawable.lucide_search, null, Modifier.offset(x = IconInset)) },
        trailingIcon = {
            if (text.text.isNotEmpty()) {
                IconAction(
                    R.drawable.lucide_x,
                    stringResource(R.string.search_clear_text),
                    Modifier.offset(x = -IconInset),
                ) {
                    text.clearText()
                    onClear()
                }
            }
        },
        inputTransformation = InputTransformation.maxLengthReject(SearchQuery.MAX_TEXT),
        keyboardOptions = KeyboardOptions(imeAction = ImeAction.Search),
        onKeyboardAction = { onSearch(text.text.toString()) },
        lineLimits = TextFieldLineLimits.SingleLine,
        shape = CircleShape,
        colors =
            SearchBarDefaults
                .inputFieldColors(
                    focusedContainerColor = ground,
                    unfocusedContainerColor = ground,
                ).copy(
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                ),
    )
}

/** How many were found, how many of those the store does not have yet, and why only texts were searched if so. */
@Composable
private fun Count(results: Results) {
    val labels = rememberLabels()
    val unknown = results.found?.unknown ?: 0
    val texts =
        listOfNotNull(
            results.count?.let { labels.count(R.plurals.timeline_count, it) },
            if (unknown > 0) labels.count(R.plurals.search_unknown, unknown) else null,
        )
    val unseen =
        when (results.pictures) {
            PictureSearch.SEARCHED -> null
            PictureSearch.DISABLED -> R.string.search_only_text_disabled
            PictureSearch.NOT_READY -> R.string.search_only_text_not_ready
            PictureSearch.UNAVAILABLE -> R.string.search_only_text_unavailable
        }
    Text(
        listOfNotNull(texts.joinToString(" · "), unseen?.let { stringResource(it) }).joinToString("\n"),
        Modifier.padding(horizontal = 20.dp, vertical = 8.dp).semantics { liveRegion = LiveRegionMode.Polite },
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyMedium,
    )
}

@Composable
private fun RecentSearches(
    recent: List<String>,
    search: Search,
    scroll: ScrollState,
    contentPadding: PaddingValues,
    onSearch: (String) -> Unit,
) {
    val scope = rememberCoroutineScope()
    Column(Modifier.fillMaxSize().verticalScroll(scroll).padding(contentPadding)) {
        if (recent.isEmpty()) return@Column
        RowGroup(label = stringResource(R.string.search_recent)) {
            recent.forEach { text ->
                GroupRow(
                    text,
                    icon = R.drawable.lucide_rotate_ccw_clock,
                    trailing = {
                        IconAction(R.drawable.lucide_x, stringResource(R.string.search_forget, text)) {
                            scope.launch { search.library.forgetSearch(text) }
                        }
                    },
                    leadsOn = false,
                ) { onSearch(text) }
            }
        }
    }
}
