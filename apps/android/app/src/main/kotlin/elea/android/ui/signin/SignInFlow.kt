package elea.android.ui.signin

import android.content.ActivityNotFoundException
import android.content.Context
import android.provider.Settings
import androidx.activity.compose.BackHandler
import androidx.browser.customtabs.CustomTabsIntent
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.net.toUri
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.createSavedStateHandle
import androidx.lifecycle.viewmodel.compose.viewModel
import androidx.navigation.NavHostController
import androidx.navigation.compose.composable
import androidx.navigation.compose.rememberNavController
import elea.android.EleaApp
import elea.android.session.SignInService
import elea.android.session.rememberLocalNetworkAccess
import elea.android.ui.PageHost
import elea.android.ui.Route
import elea.core.BrowserSignInState
import elea.core.Problem
import elea.core.SessionState
import kotlinx.coroutines.launch
import kotlinx.serialization.Serializable
import okhttp3.HttpUrl

@Serializable
private data object ServerRoute : Route

@Serializable
private data object CredentialsRoute : Route

@Serializable
private data object BrowserRoute : Route

/** From the address of the server to an account; for an [expired] one straight to signing in to it again. */
@Composable
fun SignInFlow(
    app: EleaApp,
    expired: SessionState.Expired?,
) {
    val context = LocalContext.current
    val model =
        viewModel(key = expired?.me?.id) {
            SignInViewModel(app.session, app.browserSignIn, createSavedStateHandle(), deviceName(app), app::checkServer)
                .apply { if (expired != null && server == null) server = expired.server }
        }
    val browser by app.browserSignIn.state.collectAsStateWithLifecycle()
    val controller = rememberNavController()

    LaunchedEffect(model, controller) {
        model.serverAccepted.collect { controller.navigate(CredentialsRoute) { launchSingleTop = true } }
    }
    val inBrowser = browser is BrowserSignInState.Waiting || browser is BrowserSignInState.Finishing
    LaunchedEffect(inBrowser) {
        if (inBrowser) {
            controller.navigate(BrowserRoute) { launchSingleTop = true }
        } else {
            controller.popBackStack<BrowserRoute>(inclusive = true)
        }
    }

    // Asks for the local network before the first request to a server there.
    val localNetwork = rememberLocalNetworkAccess()
    val scope = rememberCoroutineScope()
    var explained by rememberSaveable { mutableStateOf(false) }
    var afterExplaining by remember { mutableStateOf<(() -> Unit)?>(null) }
    val reach = { server: HttpUrl, attempt: (HttpUrl) -> Unit ->
        model.clearProblems()
        val connect = {
            scope.launch {
                if (localNetwork.ensure(server)) attempt(server) else model.fail(Problem.LocalNetworkDenied)
            }
            Unit
        }
        scope.launch { if (!explained && localNetwork.isMissing(server)) afterExplaining = connect else connect() }
        Unit
    }
    afterExplaining?.let { connect ->
        LocalNetworkDialog(
            onContinue = {
                explained = true
                afterExplaining = null
                connect()
            },
            onDismiss = { afterExplaining = null },
        )
    }

    val problem = model.problem ?: (browser as? BrowserSignInState.Failed)?.problem
    PageHost(controller, if (expired == null) ServerRoute else CredentialsRoute) {
        composable<ServerRoute> {
            ServerPage(
                model,
                problem,
                onContinue = { address -> model.read(address)?.let { reach(it, model::check) } },
                onBack = rememberBack(controller),
            )
        }
        composable<CredentialsRoute> {
            val server = model.server
            if (server != null) {
                CredentialsPage(
                    server,
                    model,
                    problem,
                    expired,
                    startsBrowser = browser is BrowserSignInState.Starting,
                    onSignIn = { username -> reach(server) { model.signIn(it, username) } },
                    onBrowser = { reach(server, model::signInWithBrowser) },
                    onChangeServer = {
                        if (!controller.popBackStack<ServerRoute>(inclusive = false)) controller.navigate(ServerRoute)
                    },
                    countUnsent = { app.libraries.unsent(it.me.id) },
                    onForget = { scope.launch { app.session.forget() } },
                    onBack = rememberBack(controller),
                )
            }
        }
        composable<BrowserRoute> {
            BackHandler { app.browserSignIn.cancel() }
            val page = (browser as? BrowserSignInState.Waiting)?.page
            val open = {
                if (page != null && !openInBrowser(context, page)) app.browserSignIn.fail(Problem.NoBrowser)
            }
            LaunchedEffect(page) { if (page != null && model.takeOpensBrowser()) open() }
            BrowserPage(page, open, app.browserSignIn::cancel)
        }
    }
}

/** How the page being composed goes back; null for the first one, however the stack changes while it moves out. */
@Composable
private fun rememberBack(controller: NavHostController): (() -> Unit)? =
    remember { if (controller.previousBackStackEntry == null) null else ({ controller.popBackStack() }) }

/** False when the device has no browser. */
private fun openInBrowser(
    context: Context,
    page: String,
): Boolean {
    val tab = CustomTabsIntent.Builder().setShareState(CustomTabsIntent.SHARE_STATE_OFF).build()
    return try {
        // Within the app's own task, from where the app may come back to the front by itself.
        tab.launchUrl(context, page.toUri())
        SignInService.start(context)
        true
    } catch (_: ActivityNotFoundException) {
        false
    }
}

/** What the person calls this device, as the server lists it; at most the 100 characters it takes. */
private fun deviceName(context: Context): String {
    val chosen = Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)
    return chosen?.trim()?.take(100)?.takeIf(String::isNotEmpty) ?: android.os.Build.MODEL
}
