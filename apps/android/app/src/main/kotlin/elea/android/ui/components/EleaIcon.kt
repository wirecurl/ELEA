package elea.android.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

/** How large icons are where nothing else is said. */
internal val IconSize = 22.dp

/** One of the `lucide_…` drawables, which `scripts/lucide.mjs` makes. */
@Composable
fun EleaIcon(
    @DrawableRes icon: Int,
    /** Null when a text beside the icon says the same. */
    description: String?,
    modifier: Modifier = Modifier,
    size: Dp = IconSize,
    tint: Color = LocalContentColor.current,
) {
    Icon(painterResource(icon), description, modifier.size(size), tint)
}
