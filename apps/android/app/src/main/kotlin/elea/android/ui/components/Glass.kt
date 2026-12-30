package elea.android.ui.components

import androidx.compose.foundation.border
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Shape
import androidx.compose.ui.graphics.compositeOver
import androidx.compose.ui.unit.dp
import dev.chrisbanes.haze.HazeInput
import dev.chrisbanes.haze.HazeState
import dev.chrisbanes.haze.blur.HazeBlurStyle
import dev.chrisbanes.haze.blur.HazeColorEffect
import dev.chrisbanes.haze.blur.hazeBlur
import dev.chrisbanes.haze.hazeSource
import dev.chrisbanes.haze.rememberHazeState
import elea.android.ui.theme.EleaTheme

private val LocalGlass = staticCompositionLocalOf<HazeState> { error("glass needs a GlassGround around it") }

/** Everything within shares one ground for its glass, so the tab bar sees the content of every page. */
@Composable
fun GlassGround(content: @Composable () -> Unit) {
    CompositionLocalProvider(LocalGlass provides rememberHazeState(), content = content)
}

/** What lies here shows blurred through the [glass] above it; of two sources at one place the one with more [depth]. */
@Composable
fun Modifier.glassSource(depth: Float = 0f): Modifier = hazeSource(LocalGlass.current, depth)

/** Glass that floats over the photos, as a pill unless it has another [shape]. */
@Composable
fun Modifier.floatingGlass(shape: Shape = CircleShape): Modifier =
    shadow(12.dp, shape)
        .clip(shape)
        .glass(EleaTheme.colors.glass)
        .border(1.dp, EleaTheme.colors.glassBorder, shape)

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
