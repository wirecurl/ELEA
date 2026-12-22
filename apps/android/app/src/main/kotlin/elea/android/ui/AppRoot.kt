package elea.android.ui

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.compose.composable
import androidx.navigation.compose.currentBackStackEntryAsState
import androidx.navigation.compose.rememberNavController
import androidx.navigation.toRoute
import elea.android.EleaApp
import elea.android.R
import elea.android.session.rememberLocalNetworkAccess
import elea.android.ui.components.GlassGround
import elea.android.ui.components.LocalTabBarHeight
import elea.android.ui.components.TabItem
import elea.android.ui.library.LibraryPage
import elea.android.ui.settings.LicencePage
import elea.android.ui.settings.LicencesPage
import elea.android.ui.settings.SettingsPage
import elea.android.ui.signin.SignInFlow
import elea.android.ui.theme.Motion
import elea.core.SessionState

/** Shows the library to who is signed in and the sign-in to everyone else. */
@Composable
fun AppRoot(app: EleaApp) {
    val session by app.session.state.collectAsStateWithLifecycle()
    GlassGround {
        Surface(color = MaterialTheme.colorScheme.background) {
            AnimatedContent(
                session,
                Modifier.fillMaxSize(),
                transitionSpec = { fadeIn(Motion.control()) togetherWith fadeOut(Motion.control()) },
                contentKey = {
                    when (it) {
                        SessionState.Starting -> "starting"
                        SessionState.SignedOut -> "signed-out"
                        is SessionState.Expired -> "expired"
                        is SessionState.SignedIn -> "signed-in-${it.me.id}"
                    }
                },
                label = "session",
            ) { state ->
                when (state) {
                    // Reading what is stored takes less than the start of the app; a spinner would only flash.
                    SessionState.Starting -> Box(Modifier.fillMaxSize())

                    SessionState.SignedOut -> SignInFlow(app, expired = null)

                    is SessionState.Expired -> SignInFlow(app, state)

                    is SessionState.SignedIn -> SignedInApp(app, state)
                }
            }
        }
    }
}

private enum class Tab(
    val route: Route,
    @StringRes val label: Int,
    @DrawableRes val icon: Int,
) {
    Photos(PhotosRoute, R.string.photos, R.drawable.lucide_images),
    Albums(AlbumsRoute, R.string.albums, R.drawable.lucide_square_library),
    Search(SearchRoute, R.string.search, R.drawable.lucide_search),
    Library(LibraryRoute, R.string.library, R.drawable.lucide_layers),
}

@Composable
private fun SignedInApp(
    app: EleaApp,
    account: SessionState.SignedIn,
) {
    val controller = rememberNavController()
    val nav = remember(controller) { Nav(controller) }
    val entry by controller.currentBackStackEntryAsState()
    val current = Tab.entries.firstOrNull { entry?.destination?.hasRoute(it.route::class) == true }

    // The name of the server may have come to lead to the local network since the sign-in.
    val localNetwork = rememberLocalNetworkAccess()
    LaunchedEffect(account.api) { localNetwork.ensure(account.api.server) }

    // The bar floats over the pages and takes no room from them, so nothing moves when it comes or goes.
    var barHeight by remember { mutableStateOf(0.dp) }
    val density = LocalDensity.current
    Box(Modifier.fillMaxSize()) {
        CompositionLocalProvider(LocalTabBarHeight provides barHeight) {
            PageHost(controller, PhotosRoute, Tab.entries.map { it.route::class }) {
                composable<PhotosRoute> { ComingPage(R.string.photos, R.drawable.lucide_images) }
                composable<AlbumsRoute> { ComingPage(R.string.albums, R.drawable.lucide_square_library) }
                composable<SearchRoute> { ComingPage(R.string.search, R.drawable.lucide_search) }
                composable<LibraryRoute> { LibraryPage(account, nav) }
                composable<FavouritesRoute> { ComingPage(R.string.favourites, R.drawable.lucide_heart, nav::back) }
                composable<ArchiveRoute> { ComingPage(R.string.archive, R.drawable.lucide_archive, nav::back) }
                composable<TrashRoute> { ComingPage(R.string.trash, R.drawable.lucide_trash, nav::back) }
                composable<PlacesRoute> { ComingPage(R.string.places, R.drawable.lucide_map_pin, nav::back) }
                composable<SettingsRoute> { SettingsPage(app, account, nav) }
                composable<LicencesRoute> { LicencesPage(nav) }
                composable<LicenceRoute> { LicencePage(it.toRoute<LicenceRoute>().licence, nav) }
            }
        }
        FloatingTabBar(
            Tab.entries.map { TabItem(stringResource(it.label), it.icon) },
            selected = current?.ordinal,
            onSelect = { nav.tab(Tab.entries[it].route, isOpen = it == current?.ordinal) },
            Modifier
                .align(Alignment.BottomCenter)
                .onSizeChanged { if (it.height > 0) barHeight = with(density) { it.height.toDp() } },
        )
    }
}
