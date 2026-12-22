package elea.android.ui.components

import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.HazeInput
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.blur.HazeBlurStyle
import dev.chrisbanes.haze.blur.HazeColorEffect
import dev.chrisbanes.haze.blur.hazeBlur
import dev.chrisbanes.haze.hazeSource
import dev.chrisbanes.haze.rememberHazeState

private val LocalGlass = staticCompositionLocalOf<HazeState> { error("glass needs a GlassGround around it") }

/** Everything within shares one ground for its glass, so the tab bar sees the content of every page. */
@Composable
fun GlassGround(content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalGlass provides rememberHazeState(), content = content)
}

/** What lies here shows blurred through the [glass] above it. */
@Composable
fun Modifier.glassSource(): Modifier = hazeSource(LocalGlass.current)

/** Frosted glass in the translucent [tint]. Android 11 and older cannot blur; there it is nearly opaque. */
@Composable
fun Modifier.glass(tint: Color): Modifier {
    val ground = MaterialTheme.colorScheme.background
    val style =
        remember(tint, ground) {
            HazeBlurStyle {
                blurRadius(24.dp)
                noiseFactor(0.03f)
                backgroundColor(ground)
                colorEffects(listOf(HazeColorEffect.tint(tint)))
                fallbackColorEffect(HazeColorEffect.tint(tint.compositeOver(ground).copy(alpha = 0.95f)))
            }
        }
    return hazeBlur(input = HazeInput.Sources(LocalGlass.current), style = style)
}
