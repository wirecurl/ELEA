package elea.android.ui.components

import androidx.annotation.DrawableRes
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.PlainTooltip
import androidx.compose.material3.Text
import androidx.compose.material3.TooltipAnchorPosition
import androidx.compose.material3.TooltipBox
import androidx.compose.material3.TooltipDefaults
import androidx.compose.material3.rememberTooltipState
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState

/** Does something with what is shown. Its [name] is for screen readers, and shows while a finger holds the [icon]. */
@Composable
internal fun IconAction(
    @DrawableRes icon: Int,
    name: String,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onClick: () -> Unit,
) = Named(name, modifier) {
    IconButton(onClick, enabled = enabled) { EleaIcon(icon, name) }
}

/** An [IconAction] that is on or off, which its [name] does not say: a screen reader calls it a switch. */
@Composable
internal fun IconSwitch(
    @DrawableRes icon: Int,
    name: String,
    isOn: Boolean,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onChange: (Boolean) -> Unit,
) = Named(name, modifier) {
    // Not an IconToggleButton: that leaves the long press of the tooltip to a node of its own, without a name.
    IconButton(
        { onChange(!isOn) },
        Modifier.semantics {
            role = Role.Switch
            toggleableState = ToggleableState(isOn)
        },
        enabled,
        if (isOn) {
            IconButtonDefaults.iconButtonColors(
                MaterialTheme.colorScheme.secondaryContainer,
                MaterialTheme.colorScheme.primary,
            )
        } else {
            IconButtonDefaults.iconButtonColors()
        },
    ) { EleaIcon(icon, name) }
}

/** Shows the [name] of a [button] while a finger holds it; for one that is no [IconAction]. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun Named(
    name: String,
    modifier: Modifier = Modifier,
    button: @Composable () -> Unit,
) = TooltipBox(
    TooltipDefaults.rememberTooltipPositionProvider(TooltipAnchorPosition.Above),
    tooltip = { PlainTooltip { Text(name) } },
    rememberTooltipState(),
    modifier,
    content = button,
)
