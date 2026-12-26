package elea.android.ui.components

import android.annotation.SuppressLint
import android.app.Activity
import android.content.pm.ActivityInfo
import android.view.OrientationEventListener
import androidx.activity.compose.LocalActivity
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext

/** Below this Android turns the screen as an app asks for, in dp. Larger ones show the app however they are held. */
private const val LARGE = 600

/**
 * Has the screen stay [across][isAcross], either way round, or upright for as long as it is part of the interface, also
 * for a user who does not have it turn by itself. A phone that is held upright again after that calls [onTurnedBack].
 */
@Composable
internal fun ScreenOrientation(
    isAcross: Boolean,
    onTurnedBack: () -> Unit,
) {
    val activity = LocalActivity.current ?: return
    if (LocalConfiguration.current.smallestScreenWidthDp >= LARGE) return
    LaunchedEffect(activity, isAcross) { activity.ask(isAcross) }
    DisposableEffect(activity) {
        // While it turns, the activity that comes next goes on asking.
        onDispose { if (!activity.isChangingConfigurations) activity.releaseOrientation() }
    }
    if (isAcross) TurnedBack(onTurnedBack)
}

@SuppressLint("SourceLockedOrientationActivity") // Only on phones, and only while the user looks at one photo.
private fun Activity.ask(isAcross: Boolean) {
    requestedOrientation =
        if (isAcross) {
            ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        } else {
            ActivityInfo.SCREEN_ORIENTATION_PORTRAIT
        }
}

/** Lets the screen turn as the user wants it to. */
internal fun Activity.releaseOrientation() {
    requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
}

@Composable
private fun TurnedBack(onTurnedBack: () -> Unit) {
    val context = LocalContext.current
    val act by rememberUpdatedState(onTurnedBack)
    DisposableEffect(context) {
        val turn = Turn()
        val listener =
            object : OrientationEventListener(context) {
                override fun onOrientationChanged(orientation: Int) {
                    if (turn.isBack(orientation)) act()
                }
            }
        listener.enable()
        onDispose(listener::disable)
    }
}

/** How a phone is held, by the degrees it is turned clockwise. */
internal class Turn {
    private var wasAcross = false

    /** Whether it is upright now and was held across before. Lying flat it is neither. */
    fun isBack(degrees: Int): Boolean {
        if (degrees in 60..120 || degrees in 240..300) wasAcross = true
        return wasAcross && (degrees in 0..25 || degrees in 335..359)
    }
}
