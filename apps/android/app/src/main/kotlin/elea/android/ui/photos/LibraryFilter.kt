package elea.android.ui.photos

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.store.Scope

private enum class Shown(
    val scope: Scope,
    @StringRes val label: Int,
    @DrawableRes val icon: Int,
) {
    BOTH(Scope.ALL, R.string.library_both, R.drawable.lucide_list_filter),
    PERSONAL(Scope.PERSONAL, R.string.library_personal, R.drawable.lucide_user),
    SHARED(Scope.SHARED, R.string.library_shared, R.drawable.lucide_users),
}

/** A button that tells which libraries are shown, coloured while one is left out, and lets the user choose. */
@Composable
internal fun LibraryFilter(
    current: Scope,
    onChange: (Scope) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    val shown = Shown.entries.first { it.scope == current }
    Box {
        IconButton({ open = true }) {
            EleaIcon(
                shown.icon,
                stringResource(R.string.library_filter, stringResource(shown.label)),
                tint = if (current == Scope.ALL) LocalContentColor.current else MaterialTheme.colorScheme.primary,
            )
        }
        DropdownMenu(open, onDismissRequest = { open = false }, Modifier.selectableGroup()) {
            Shown.entries.forEach { choice ->
                val isCurrent = choice == shown
                DropdownMenuItem(
                    text = { Text(stringResource(choice.label)) },
                    onClick = {
                        open = false
                        onChange(choice.scope)
                    },
                    Modifier.semantics {
                        role = Role.RadioButton
                        selected = isCurrent
                    },
                    leadingIcon = { EleaIcon(choice.icon, null, size = 20.dp) },
                    trailingIcon = { if (isCurrent) EleaIcon(R.drawable.lucide_check, null, size = 20.dp) },
                )
            }
        }
    }
}
