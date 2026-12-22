package elea.android.ui

import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.displayCutout
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemBars
import androidx.compose.foundation.layout.union
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import elea.android.ui.components.TabBar
import elea.android.ui.components.TabItem
import elea.android.ui.theme.Motion

/** The tab bar at its place above the system's navigation. It slides away while no tab is [selected]. */
@Composable
fun FloatingTabBar(
    tabs: List<TabItem>,
    selected: Int?,
    onSelect: (Int) -> Unit,
    modifier: Modifier = Modifier,
) {
    // On its way out the bar still shows the tab the page was opened from.
    var last by remember { mutableIntStateOf(0) }
    if (selected != null) last = selected
    // The keyboard covers the bar instead of pushing it up.
    val insets = WindowInsets.systemBars.union(WindowInsets.displayCutout)
    AnimatedVisibility(
        visible = selected != null,
        modifier,
        enter = fadeIn(Motion.page()) + slideInVertically(Motion.page()) { it },
        exit = fadeOut(Motion.control()) + slideOutVertically(Motion.control()) { it },
    ) {
        TabBar(
            tabs,
            last,
            onSelect,
            Modifier
                .windowInsetsPadding(insets.only(WindowInsetsSides.Bottom + WindowInsetsSides.Horizontal))
                .padding(12.dp),
        )
    }
}
