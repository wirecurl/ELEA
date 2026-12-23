package elea.android.ui.components

import androidx.annotation.StringRes
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.store.Scope

private val Scope.label: Int
    @StringRes get() =
        when (this) {
            Scope.ALL -> R.string.scope_all
            Scope.PERSONAL -> R.string.scope_personal
            Scope.SHARED -> R.string.scope_shared
        }

/** Chooses which libraries a page shows, below its title. */
@Composable
internal fun ScopeChips(
    current: Scope,
    onChange: (Scope) -> Unit,
) {
    Row(
        Modifier
            .windowInsetsPadding(WindowInsets.safeDrawing.only(WindowInsetsSides.Horizontal))
            .fillMaxWidth()
            .horizontalScroll(rememberScrollState())
            .padding(horizontal = 16.dp, vertical = 4.dp),
        Arrangement.spacedBy(8.dp),
    ) {
        Scope.entries.forEach {
            FilterChip(it == current, { onChange(it) }, label = { Text(stringResource(it.label)) })
        }
    }
}
