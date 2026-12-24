package elea.android.ui.places

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalUriHandler
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon

/** What the map is made of and whose it is; [link] tells more. */
internal enum class MapSource(
    @StringRes val credit: Int,
    val link: String,
) {
    MAP(R.string.places_map_osm, "https://www.openstreetmap.org/copyright"),
    NAMES(R.string.places_map_names, "https://www.geonames.org/"),
    NAMES_LICENCE(R.string.places_map_names_licence, "https://creativecommons.org/licenses/by/4.0/"),
}

/**
 * Whose map it is, small in its corner, and all about it once asked. OpenStreetMap wants its name to be seen without
 * asking.
 */
@Composable
internal fun MapCredit(modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(false) }
    val browser = LocalUriHandler.current
    Box(modifier) {
        Surface(
            onClick = { open = true },
            Modifier.semantics { role = Role.Button },
            shape = CircleShape,
            color = MaterialTheme.colorScheme.surfaceContainer,
            shadowElevation = 2.dp,
        ) {
            Row(
                Modifier.padding(start = 10.dp, top = 4.dp, end = 6.dp, bottom = 4.dp),
                Arrangement.spacedBy(4.dp),
                Alignment.CenterVertically,
            ) {
                Text("© OpenStreetMap", style = MaterialTheme.typography.labelSmall)
                EleaIcon(R.drawable.lucide_info, stringResource(R.string.places_map_about), size = 14.dp)
            }
        }
        DropdownMenu(open, onDismissRequest = { open = false }) {
            MapSource.entries.forEach { source ->
                DropdownMenuItem(
                    text = { Text(stringResource(source.credit)) },
                    onClick = {
                        open = false
                        try {
                            browser.openUri(source.link)
                        } catch (_: IllegalArgumentException) {
                            // There is no browser.
                        }
                    },
                    trailingIcon = { EleaIcon(R.drawable.lucide_external_link, null, size = 18.dp) },
                    // Large text takes several lines, which must not run into those of the next row.
                    contentPadding = PaddingValues(horizontal = 12.dp, vertical = 8.dp),
                )
            }
        }
    }
}
