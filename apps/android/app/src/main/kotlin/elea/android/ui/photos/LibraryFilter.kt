package elea.android.ui.photos

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.IconButton
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import elea.android.R
import elea.android.ui.components.ChoiceItem
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Named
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
        val name = stringResource(R.string.library_filter, stringResource(shown.label))
        Named(name) {
            IconButton({ open = true }) {
                val tint = if (current == Scope.ALL) LocalContentColor.current else MaterialTheme.colorScheme.primary
                EleaIcon(shown.icon, name, tint = tint)
            }
        }
        DropdownMenu(open, onDismissRequest = { open = false }, Modifier.selectableGroup()) {
            Shown.entries.forEach { choice ->
                ChoiceItem(choice.label, choice.icon, isCurrent = choice == shown) {
                    open = false
                    onChange(choice.scope)
                }
            }
        }
    }
}
