package elea.android.ui.components

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R

/** One of several choices in a menu, of which exactly one [isCurrent]. */
@Composable
internal fun ChoiceItem(
    @StringRes label: Int,
    @DrawableRes icon: Int,
    isCurrent: Boolean,
    onClick: () -> Unit,
) = DropdownMenuItem(
    text = { Text(stringResource(label)) },
    onClick = onClick,
    Modifier.semantics {
        role = Role.RadioButton
        selected = isCurrent
    },
    leadingIcon = { EleaIcon(icon, null, size = 20.dp) },
    trailingIcon = { if (isCurrent) EleaIcon(R.drawable.lucide_check, null, size = 20.dp) },
)
