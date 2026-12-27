package elea.android.ui

import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
import androidx.navigation.toRoute
import elea.android.ui.settings.Licence
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.SharedFlow
import kotlinx.coroutines.flow.asSharedFlow
import kotlinx.serialization.Serializable

@Serializable
data object PhotosRoute : Route

@Serializable
data object AlbumsRoute : Route

@Serializable
data object SearchRoute : Route

@Serializable
data object LibraryRoute : Route

@Serializable
data object FavouritesRoute : Route

@Serializable
data object ArchiveRoute : Route

@Serializable
data object TrashRoute : Route

/** What the user hides. */
@Serializable
data object HiddenRoute : Route

@Serializable
data object PlacesRoute : Route

/** The photos of a place, by its id; the rest is what the page says of it. */
@Serializable
data class PlaceRoute(
    val id: Long,
    val city: String,
    val region: String?,
    val countryCode: String,
    val germanCity: String? = null,
    val germanRegion: String? = null,
) : Route

@Serializable
data object CollectionsRoute : Route

/** The photos of a collection, by its [key]. */
@Serializable
data class CollectionRoute(
    val key: String,
) : Route

@Serializable
data object TripsRoute : Route

/** The photos of the trip with this [id]. */
@Serializable
data class TripRoute(
    val id: String,
) : Route

@Serializable
data object PeopleRoute : Route

/** A person, by their [id]. */
@Serializable
data class PersonRoute(
    val id: String,
) : Route

/** Who may be whom, for the user to answer. */
@Serializable
data object PeopleReviewRoute : Route

/**
 * The memory of a [day], as ISO writes it, in an earlier [year] and the libraries of a scope, by its key. It opens with all
 * its photos picked if it [picks].
 */
@Serializable
data class MemoryRoute(
    val day: String,
    val year: Int,
    val scope: String,
    val picks: Boolean = false,
) : Route

@Serializable
data class AlbumRoute(
    val id: String,
) : Route

/** Whom the album is shared with. */
@Serializable
data class AlbumMembersRoute(
    val album: String,
) : Route

@Serializable
data class AlbumLinksRoute(
    val album: String,
) : Route

@Serializable
data class NewAlbumLinkRoute(
    val album: String,
) : Route

@Serializable
data class EditAlbumLinkRoute(
    val album: String,
    val link: String,
) : Route

@Serializable
data object NewSmartAlbumRoute : Route

/** A new smart album from what the search is set to. */
@Serializable
data object SearchAsAlbumRoute : Route

/** The criteria of a smart album. */
@Serializable
data class CriteriaRoute(
    val album: String,
) : Route

@Serializable
data object SharedLibraryRoute : Route

@Serializable
data object ContributionRulesRoute : Route

@Serializable
data object NoticesRoute : Route

/** What the notice with this id tells of that is still in the trash. */
@Serializable
data class NoticeTrashRoute(
    val notice: String,
) : Route

/** What guests sent through links. */
@Serializable
data object GuestsRoute : Route

@Serializable
data object SettingsRoute : Route

@Serializable
data object BackupRoute : Route

@Serializable
data object BackupSetupRoute : Route

@Serializable
data object BackupFoldersRoute : Route

@Serializable
data object BackupFailedRoute : Route

@Serializable
data object FreeSpaceRoute : Route

@Serializable
data object LicencesRoute : Route

@Serializable
data class LicenceRoute(
    val licence: Licence,
) : Route

/** Where pages can go; keeps the navigation library out of them. */
class Nav(
    private val controller: NavHostController,
) {
    private val _reselected = MutableSharedFlow<Route>(extraBufferCapacity = 1)

    /** Emits a tab that was tapped while it was open: its page scrolls to its start. */
    val reselected: SharedFlow<Route> = _reselected.asSharedFlow()

    /** Opens a page above the current one. Tapping twice does not open it twice. */
    fun open(route: Route) = controller.navigate(route) { launchSingleTop = true }

    /** Opens the page of a person, also above that of another one, where [open] would take its place. */
    fun openPerson(id: String) {
        val current = controller.currentBackStackEntry
        val isOpen = current?.destination?.hasRoute<PersonRoute>() == true && current.toRoute<PersonRoute>().id == id
        if (!isOpen) controller.navigate(PersonRoute(id))
    }

    /** Opens a memory from outside the app, in place of one that is open. */
    fun openMemory(memory: MemoryRoute) {
        val current = controller.currentBackStackEntry?.takeIf { it.destination.hasRoute<MemoryRoute>() }
        if (current?.toRoute<MemoryRoute>() == memory) return
        if (current != null) controller.popBackStack()
        controller.navigate(memory)
    }

    /** Leads back to the tab with all photos. */
    fun openPhotos() {
        controller.popBackStack(PhotosRoute, inclusive = false, saveState = true)
    }

    /** Switches to a tab, which keeps its place while another one is open. Back leads to the first tab. */
    fun tab(
        route: Route,
        isOpen: Boolean,
    ) {
        if (isOpen) {
            _reselected.tryEmit(route)
            return
        }
        controller.navigate(route) {
            popUpTo(controller.graph.findStartDestination().id) { saveState = true }
            launchSingleTop = true
            restoreState = true
        }
    }

    /** Opens the tab for the search as if nobody had been there, also from within it. */
    fun openSearch() =
        controller.navigate(SearchRoute) {
            popUpTo(controller.graph.findStartDestination().id) { saveState = true }
        }

    fun back() {
        controller.popBackStack()
    }
}
