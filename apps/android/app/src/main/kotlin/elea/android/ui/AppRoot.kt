package elea.android.ui

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.EleaApp
import elea.android.R
import elea.android.ui.components.GlassGround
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

                    is SessionState.SignedIn -> ComingPage(R.string.photos, R.drawable.lucide_images)
                }
            }
        }
    }
}
