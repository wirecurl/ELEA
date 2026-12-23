package elea.android.ui

import androidx.navigation.NavGraph.Companion.findStartDestination
import androidx.navigation.NavHostController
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

@Serializable
data object PlacesRoute : Route

/** The photos of a place, by its id, in the libraries of a scope, by its key; the rest is what the page says of it. */
@Serializable
data class PlaceRoute(
    val id: Long,
    val scope: String,
    val city: String,
    val region: String?,
    val countryCode: String,
) : Route

/** The memory of a [day], as ISO writes it, in an earlier [year] and the libraries of a scope, by its key. */
@Serializable
data class MemoryRoute(
    val day: String,
    val year: Int,
    val scope: String,
) : Route

@Serializable
data class AlbumRoute(
    val id: String,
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

    fun back() {
        controller.popBackStack()
    }
}
