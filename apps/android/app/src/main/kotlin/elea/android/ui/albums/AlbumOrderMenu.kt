package elea.android.ui.albums

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.IconButton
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
import elea.store.AlbumOrder

private enum class OrderChoice(
    val order: AlbumOrder,
    @StringRes val label: Int,
    @DrawableRes val icon: Int,
) {
    OLDEST(AlbumOrder.OLDEST, R.string.sort_oldest, R.drawable.lucide_calendar_arrow_up),
    NEWEST(AlbumOrder.NEWEST, R.string.sort_newest, R.drawable.lucide_calendar_arrow_down),
    ADDED(AlbumOrder.ADDED, R.string.sort_added, R.drawable.lucide_clock_plus),
}

/** A button that lets the user choose what an album goes by. */
@Composable
internal fun AlbumOrderMenu(
    current: AlbumOrder,
    onChange: (AlbumOrder) -> Unit,
) {
    var open by remember { mutableStateOf(false) }
    Box {
        IconButton({ open = true }) {
            EleaIcon(R.drawable.lucide_arrow_up_down, stringResource(R.string.sort_label))
        }
        DropdownMenu(open, onDismissRequest = { open = false }, Modifier.selectableGroup()) {
            OrderChoice.entries.forEach { choice ->
                ChoiceItem(choice.label, choice.icon, isCurrent = choice.order == current) {
                    open = false
                    if (choice.order != current) onChange(choice.order)
                }
            }
        }
    }
}
