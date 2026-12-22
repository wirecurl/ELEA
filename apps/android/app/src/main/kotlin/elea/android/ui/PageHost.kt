package elea.android.ui

import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.AnimatedContentTransitionScope.SlideDirection
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.navigation.NavBackStackEntry
import androidx.navigation.NavDestination.Companion.hasRoute
import androidx.navigation.NavGraphBuilder
import androidx.navigation.NavHostController
import androidx.navigation.compose.NavHost
import elea.android.ui.theme.Motion
import kotlin.reflect.KClass

/** How far the page below gives way to the one above it. */
private const val PARALLAX = 4

/**
 * Shows the pages of [controller]. A page comes in from the side over the one before, which gives way a little, and
 * goes back the same way, following the finger of the back gesture. [tabs] lie beside each other instead and fade.
 */
@Composable
fun PageHost(
    controller: NavHostController,
    start: Route,
    tabs: List<KClass<out Route>> = emptyList(),
    pages: NavGraphBuilder.() -> Unit,
) {
    fun NavBackStackEntry.isTab() = tabs.any { destination.hasRoute(it) }

    fun Transition.betweenTabs() = initialState.isTab() && targetState.isTab()

    val opening: Transition.() -> EnterTransition = {
        if (betweenTabs()) fadeIn(Motion.fadeIn()) else slideIntoContainer(SlideDirection.Start, Motion.page())
    }
    val covered: Transition.() -> ExitTransition = {
        if (betweenTabs()) {
            fadeOut(Motion.fadeOut())
        } else {
            slideOutOfContainer(SlideDirection.Start, Motion.page()) { it / PARALLAX }
        }
    }
    val uncovered: Transition.() -> EnterTransition = {
        if (betweenTabs()) {
            fadeIn(Motion.fadeIn())
        } else {
            slideIntoContainer(SlideDirection.End, Motion.page()) { it / PARALLAX }
        }
    }
    val closing: Transition.() -> ExitTransition = {
        if (betweenTabs()) fadeOut(Motion.fadeOut()) else slideOutOfContainer(SlideDirection.End, Motion.page())
    }
    NavHost(
        controller,
        start,
        Modifier.fillMaxSize(),
        enterTransition = opening,
        exitTransition = covered,
        popEnterTransition = uncovered,
        popExitTransition = closing,
        predictivePopEnterTransition = { uncovered() },
        predictivePopExitTransition = { closing() },
        builder = pages,
    )
}

private typealias Transition = AnimatedContentTransitionScope<NavBackStackEntry>
