package elea.android.ui.collections

import android.content.res.Resources
import android.graphics.Bitmap
import androidx.annotation.StringRes
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.SnackbarHostState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.Nav
import elea.android.ui.TripRoute
import elea.android.ui.albums.MenuItem
import elea.android.ui.components.NameDialog
import elea.android.ui.photos.AboutCover
import elea.android.ui.photos.CoverTile
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.Labels
import elea.android.ui.photos.offer
import elea.store.Library
import elea.store.Pin
import elea.store.Trip
import elea.store.TripChange
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

/** Changes trips, says so in [messages] unless the page shows it, and takes it back if the user wants that. */
@Stable
internal class TripEdits(
    private val library: Library,
    private val resources: Resources,
    private val work: CoroutineScope,
    private val messages: SnackbarHostState?,
    val ask: (Trip) -> Unit,
) {
    fun rename(
        trip: Trip,
        name: String,
    ) {
        work.launch { library.change(TripChange.Rename(trip.id, name)) }
    }

    fun removeName(trip: Trip) =
        change(TripChange.Rename(trip.id, null), TripChange.Rename(trip.id, trip.name), R.string.trip_name_removed)

    fun hide(trip: Trip) =
        change(
            TripChange.Hide(trip.id, !trip.isHidden),
            TripChange.Hide(trip.id, trip.isHidden),
            if (trip.isHidden) R.string.trip_shown else R.string.trip_hidden,
        )

    private fun change(
        change: TripChange,
        back: TripChange,
        @StringRes done: Int,
    ) {
        work.launch {
            if (!library.change(change)) return@launch
            val takesBack = messages?.offer(resources.getString(done), resources.getString(R.string.undo))
            if (takesBack == true) library.change(back)
        }
    }
}

/** What changes the [trips], and the question for the name of one of them. */
@Composable
internal fun rememberTripEdits(
    library: Library,
    trips: List<Trip>,
    messages: SnackbarHostState? = null,
): TripEdits {
    val work = rememberCoroutineScope()
    val resources = LocalResources.current
    var asked by rememberSaveable { mutableStateOf<String?>(null) }
    val edits =
        remember(library, resources, work, messages) {
            TripEdits(library, resources, work, messages) { asked = it.id }
        }
    trips.firstOrNull { it.id == asked }?.let { trip ->
        NameDialog(
            stringResource(R.string.trip_name_title),
            stringResource(R.string.save),
            onConfirm = {
                asked = null
                edits.rename(trip, it)
            },
            onDismiss = { asked = null },
            initial = trip.name.orEmpty(),
        )
    }
    return edits
}

/** What can be done with a [trip], in a menu that [choose] closes. */
@Composable
internal fun TripMenuItems(
    trip: Trip,
    edits: TripEdits,
    choose: (() -> Unit) -> Unit,
) {
    val rename = if (trip.name == null) R.string.trip_add_name else R.string.trip_rename
    MenuItem(R.drawable.lucide_pencil, rename) { choose { edits.ask(trip) } }
    if (trip.name != null) {
        MenuItem(R.drawable.lucide_pencil_off, R.string.trip_remove_name) { choose { edits.removeName(trip) } }
    }
    HorizontalDivider()
    if (trip.isHidden) {
        MenuItem(R.drawable.lucide_eye, R.string.trip_show) { choose { edits.hide(trip) } }
    } else {
        MenuItem(R.drawable.lucide_eye_off, R.string.trip_hide) { choose { edits.hide(trip) } }
    }
}

@Composable
internal fun TripTile(
    trip: Trip,
    edits: TripEdits,
    covers: ImageLoader<Bitmap>,
    labels: Labels,
    nav: Nav,
    modifier: Modifier = Modifier,
) {
    val name = labels.name(trip)
    HeldTile(
        name,
        hasMenu = true,
        onOpen = { nav.open(TripRoute(trip.id)) },
        modifier,
        menu = { choose ->
            // What is hidden does not show among the pins either.
            if (!trip.isHidden) PinMenuItem(Pin.OfTrip(trip.id), choose, below = true)
            TripMenuItems(trip, edits, choose)
        },
    ) { CoverTile(trip.cover, covers, name, it) { AboutCover(labels.days(trip.firstDay, trip.lastDay)) } }
}
