package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.theme.EleaTheme
import elea.android.ui.theme.Motion

/** Says over the photo [what] to touch for what is being picked, or what came of it; null while nothing is. */
@Composable
internal fun BoxScope.PickSign(what: String?) {
    val colours = EleaTheme.colors
    // It goes with the words it had.
    var last by remember { mutableStateOf("") }
    SideEffect { if (what != null) last = what }
    AnimatedVisibility(
        what != null,
        Modifier.align(Alignment.BottomCenter).padding(16.dp),
        enter = fadeIn(Motion.fadeIn()),
        exit = fadeOut(Motion.fadeOut()),
    ) {
        Text(
            what ?: last,
            Modifier
                .semantics { liveRegion = LiveRegionMode.Polite }
                .clip(MaterialTheme.shapes.large)
                .background(colours.markEdge)
                .padding(horizontal = 16.dp, vertical = 6.dp),
            color = colours.mark,
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.bodyMedium,
        )
    }
}

/** What to tap, or why nothing came of it; null while it is off. */
@Composable
internal fun PhotoPicker<*>.told(
    @StringRes about: Int,
): String? = if (isOn) stringResource(unpicked?.text ?: about) else null

/** The names of the ranges that were touched, or what to touch. */
@Composable
internal fun RangeTool.told(): String {
    val ranges = aimed ?: return stringResource(R.string.edit_aim_about)
    if (ranges.isEmpty()) return stringResource(R.string.edit_aim_colourless)
    return ranges.map { stringResource(it.label) }.joinToString()
}
