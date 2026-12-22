package elea.android.ui

import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.Page
import elea.android.ui.components.pageScroll

/** A page in its place whose content the app cannot show yet, which it says. */
@Composable
fun ComingPage(
    @StringRes title: Int,
    @DrawableRes icon: Int,
    onBack: (() -> Unit)? = null,
) {
    val scroll = rememberScrollState()
    Page(stringResource(title), scroll.pageScroll(), onBack = onBack) { covered ->
        Column(
            Modifier
                .fillMaxSize()
                .verticalScroll(scroll)
                .padding(covered)
                .padding(horizontal = 40.dp, vertical = 72.dp),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterHorizontally,
        ) {
            EleaIcon(icon, null, size = 36.dp, tint = MaterialTheme.colorScheme.onSurfaceVariant)
            Text(
                stringResource(R.string.coming_title),
                style = MaterialTheme.typography.titleLarge,
                textAlign = TextAlign.Center,
            )
            Text(
                stringResource(R.string.coming_text, stringResource(R.string.app_name)),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyLarge,
                textAlign = TextAlign.Center,
            )
        }
    }
}
