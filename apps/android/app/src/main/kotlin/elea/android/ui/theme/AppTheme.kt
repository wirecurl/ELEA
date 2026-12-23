package elea.android.ui.theme

import android.graphics.Color
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.Appearance
import elea.android.ThemeChoice

/** The theme the user chose, for all of an activity and the bars of the system around it. */
@Composable
fun ComponentActivity.AppTheme(
    appearance: Appearance,
    content: @Composable () -> Unit,
) {
    val theme by appearance.theme.collectAsStateWithLifecycle()
    val dark =
        when (theme) {
            ThemeChoice.System -> isSystemInDarkTheme()
            ThemeChoice.Light -> false
            ThemeChoice.Dark -> true
        }
    DisposableEffect(dark) {
        val bars = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { dark }
        enableEdgeToEdge(bars, bars)
        onDispose {}
    }
    EleaTheme(dark, content)
}
