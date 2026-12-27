package elea.android.ui.components

import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.focusProperties
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.semantics.clearAndSetSemantics

/** Keeps a screen reader and the focus of the keys away from what something else covers, as long as it [isCovered]. */
@Composable
fun Modifier.covered(isCovered: Boolean): Modifier {
    val focus = LocalFocusManager.current
    var hasFocus by remember { mutableStateOf(false) }
    // `canFocus` does not reach into what scrolls: what has the focus there would keep it, and more could enter.
    if (isCovered && hasFocus) SideEffect { focus.clearFocus() }
    val hidden = if (isCovered) clearAndSetSemantics {} else this
    return hidden.onFocusChanged { hasFocus = it.hasFocus }.focusProperties {
        if (isCovered) {
            canFocus = false
            onEnter = { cancelFocusChange() }
        }
    }
}
