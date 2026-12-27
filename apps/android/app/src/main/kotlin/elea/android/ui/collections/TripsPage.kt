package elea.android.ui.collections

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.TripRoute
import elea.android.ui.components.IconAction
import elea.android.ui.components.IconSwitch
import elea.android.ui.components.Page
import elea.android.ui.components.PageScroll
import elea.android.ui.components.pageScroll
import elea.android.ui.photos.Absence
import elea.android.ui.photos.Empty
import elea.android.ui.photos.LeftOutFilter
import elea.android.ui.photos.Messages
import elea.android.ui.photos.PhotosPage
import elea.android.ui.photos.Refreshing
import elea.android.ui.photos.ShownLibraries
import elea.android.ui.photos.Statement
import elea.android.ui.photos.StatusPill
import elea.android.ui.photos.rememberCovers
import elea.android.ui.photos.rememberLabels
import elea.android.ui.photos.rememberPhotos
import elea.android.ui.photos.rememberPhotosState
import elea.store.Library
import elea.store.Pin
import elea.store.Scope
import elea.store.Subject
import elea.store.TimelineView
import elea.store.Trip
import kotlinx.coroutines.launch

private val NoTrips = Absence(R.drawable.lucide_luggage, R.string.trips_empty_title, R.string.trips_empty_text)

/** All trips, the latest first, and on demand those the user hid. */
@Composable
internal fun TripsPage(
    library: Library,
    libraries: ShownLibraries,
    nav: Nav,
) {
    val scope = libraries.scope
    var showsHidden by rememberSaveable { mutableStateOf(false) }
    val trips by remember(library, scope) { library.trips(scope) }.collectAsStateWithLifecycle(null)
    val status by library.status.collectAsStateWithLifecycle()
    val covers = rememberCovers(library)
    val messages = remember { SnackbarHostState() }
    val edits = rememberTripEdits(library, trips.orEmpty(), messages)
    val grid = rememberLazyGridState()
    val empty = rememberScrollState()
    val labels = rememberLabels()
    val work = rememberCoroutineScope()
    LaunchedEffect(covers, status.problem) { if (status.problem == null) covers.retry() }

    val all = trips
    val (hidden, shown) = all.orEmpty().partition { it.isHidden }
    val isEmpty = all?.isEmpty() == true
    Page(
        stringResource(R.string.trips),
        remember(isEmpty) { if (isEmpty) PageScroll { empty.value } else grid.pageScroll() },
        onBack = nav::back,
        actions = {
            LeftOutFilter(libraries)
            if (hidden.isNotEmpty()) {
                val icon = if (showsHidden) R.drawable.lucide_eye else R.drawable.lucide_eye_off
                IconSwitch(icon, stringResource(R.string.trips_show_hidden), showsHidden) { showsHidden = it }
            }
        },
    ) { covered ->
        Box(Modifier.fillMaxSize()) {
            Refreshing(library::refresh, covered) {
                when {
                    // Reading the store takes less than the page takes to come in; a spinner would only flash.
                    all == null -> {}

                    isEmpty -> {
                        Empty(NoTrips, status, empty, covered) { work.launch { library.refresh() } }
                    }

                    else -> {
                        TileGrid(all.associate { it.key to it.cover }, covers, grid, covered) {
                            items(shown, key = { it.key }) {
                                TripTile(it, edits, covers, labels, nav, Modifier.animateItem())
                            }
                            if (showsHidden && hidden.isNotEmpty()) {
                                item("hidden", WholeLine) { GroupTitle(R.string.trips_hidden) }
                                items(hidden, key = { it.key }) {
                                    TripTile(it, edits, covers, labels, nav, Modifier.animateItem())
                                }
                            } else if (shown.isEmpty()) {
                                item("all hidden", WholeLine) {
                                    AboutCollections(stringResource(R.string.trips_all_hidden))
                                }
                            }
                        }
                    }
                }
            }
            val floats = Modifier.align(Alignment.BottomCenter).padding(covered)
            if (all != null && !isEmpty) StatusPill(status, size = null, labels, floats)
            Messages(library, messages, floats)
        }
    }
}

/** The photos and videos of a trip. */
@Composable
internal fun TripPage(
    library: Library,
    libraries: ShownLibraries,
    route: TripRoute,
    onBack: () -> Unit,
) {
    // One library alone may hold nothing of a trip there is.
    val trips by remember(library) { library.trips(Scope.ALL) }.collectAsStateWithLifecycle(null)
    val trip = trips?.firstOrNull { it.id == route.id }
    val photos = rememberPhotos(library, TimelineView.LIBRARY, libraries.scope, Subject(trip = route.id))
    val state = rememberPhotosState()
    val labels = rememberLabels()
    val messages = remember { SnackbarHostState() }
    val edits = rememberTripEdits(library, listOfNotNull(trip), messages)
    val nothing: (@Composable (PaddingValues) -> Unit)? =
        if (trips != null && photos.timeline?.size == 0) {
            { covered ->
                Statement(
                    NoTrips.icon,
                    if (trip == null) R.string.trip_not_found_title else R.string.trip_empty_title,
                    if (trip == null) R.string.trip_not_found_text else R.string.trip_empty_text,
                    state.empty,
                    covered,
                )
            }
        } else {
            null
        }
    PhotosPage(
        photos,
        trip?.let(labels::name) ?: stringResource(R.string.trips).takeIf { trips != null }.orEmpty(),
        state,
        onBack,
        actions = {
            LeftOutFilter(libraries)
            if (trip != null) {
                if (!trip.isHidden) PinAction(Pin.OfTrip(trip.id))
                TripMenu(trip, edits)
            }
        },
        header = {
            if (trip != null) {
                Box(
                    Modifier
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
                        .padding(start = 20.dp, end = 20.dp, bottom = 12.dp),
                ) {
                    AboutCollections(
                        listOfNotNull(
                            labels.days(trip.firstDay, trip.lastDay),
                            photos.timeline?.let { labels.count(R.plurals.timeline_count, it.size) },
                            stringResource(R.string.trips_hidden).takeIf { trip.isHidden },
                        ).joinToString(" · "),
                    )
                }
            }
        },
        instead = nothing,
        messages = messages,
    )
}

@Composable
private fun TripMenu(
    trip: Trip,
    edits: TripEdits,
) {
    var asks by remember { mutableStateOf(false) }
    Box {
        IconAction(R.drawable.lucide_ellipsis_vertical, stringResource(R.string.trip_actions)) { asks = true }
        DropdownMenu(asks, { asks = false }) {
            TripMenuItems(trip, edits) { action ->
                asks = false
                action()
            }
        }
    }
}
