package elea.android.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.IconButton
import androidx.compose.material3.IconButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.photos.Labels
import elea.store.PhotoLabels

/** So many [stars], to look at. */
@Composable
internal fun Stars(
    stars: Int,
    labels: Labels,
) {
    val name = labels.count(R.plurals.rating_stars, stars)
    Row(
        Modifier.height(24.dp).clearAndSetSemantics { contentDescription = name },
        Arrangement.spacedBy(2.dp),
        Alignment.CenterVertically,
    ) {
        repeat(stars) { EleaIcon(R.drawable.lucide_star_filled, null, size = 16.dp) }
    }
}

/** Asks for one to five [stars]. A tap on the chosen one takes them away. */
@Composable
internal fun StarPicker(
    stars: Int?,
    labels: Labels,
    onChoose: (Int?) -> Unit,
) = Row(Modifier.selectableGroup()) {
    PhotoLabels.STARS.forEach { star ->
        val name = labels.count(R.plurals.rating_stars, star)
        val isLit = stars != null && star <= stars
        val colors = MaterialTheme.colorScheme
        Named(name) {
            IconButton(
                { onChoose(star.takeUnless { it == stars }) },
                Modifier.semantics {
                    role = Role.RadioButton
                    selected = star == stars
                },
                colors =
                    IconButtonDefaults.iconButtonColors(
                        contentColor = if (isLit) colors.primary else colors.onSurfaceVariant,
                    ),
            ) { EleaIcon(if (isLit) R.drawable.lucide_star_filled else R.drawable.lucide_star, name) }
        }
    }
}
