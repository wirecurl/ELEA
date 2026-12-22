package elea.android.ui.theme

import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

// The colours of the web app: neutral greys without a hue, so the ground never tints the photos, and blue as the
// one accent.
private val Light =
    lightColorScheme(
        primary = Color(0xFF1F6DB9),
        onPrimary = Color(0xFFFCFCFC),
        background = Color(0xFFF7F7F7),
        onBackground = Color(0xFF161616),
        surface = Color(0xFFF7F7F7),
        onSurface = Color(0xFF161616),
        surfaceContainer = Color(0xFFFFFFFF),
        surfaceContainerHigh = Color(0xFFE9E9E9),
        onSurfaceVariant = Color(0xFF5D5D5D),
        outlineVariant = Color(0xFFDEDEDE),
        error = Color(0xFFD02C2A),
    )

private val Dark =
    darkColorScheme(
        primary = Color(0xFF6AA9ED),
        onPrimary = Color(0xFF0D0D0D),
        background = Color(0xFF0C0C0C),
        onBackground = Color(0xFFF2F2F2),
        surface = Color(0xFF0C0C0C),
        onSurface = Color(0xFFF2F2F2),
        surfaceContainer = Color(0xFF161616),
        surfaceContainerHigh = Color(0xFF242424),
        onSurfaceVariant = Color(0xFF9E9E9E),
        outlineVariant = Color(0x1AFFFFFF),
        error = Color(0xFFFA686A),
    )

@Composable
fun EleaTheme(
    dark: Boolean = isSystemInDarkTheme(),
    content: @Composable () -> Unit,
) {
    MaterialTheme(colorScheme = if (dark) Dark else Light, content = content)
}
