package elea.android.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import elea.android.R

/** A page of text and fields one below the other, which scrolls as a whole. */
@Composable
fun Form(
    title: String,
    onBack: (() -> Unit)?,
    actions: @Composable RowScope.() -> Unit = {},
    content: @Composable ColumnScope.() -> Unit,
) {
    val scroll = rememberScrollState()
    Page(title, scroll.pageScroll(), onBack = onBack, actions = actions) { covered ->
        Readable(Modifier.fillMaxSize().verticalScroll(scroll).padding(covered)) {
            Column(
                Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 4.dp),
                Arrangement.spacedBy(16.dp),
                content = content,
            )
        }
    }
}

/** What a [Form] is for; while [busy] it cannot be pressed again. */
@Composable
fun MainButton(
    text: String,
    enabled: Boolean = true,
    busy: Boolean = false,
    onClick: () -> Unit,
) {
    Button(onClick, Modifier.fillMaxWidth().heightIn(min = 52.dp), enabled && !busy) {
        if (busy) Progress() else Text(text)
    }
}

/** Makes the first of what is listed here, in the middle of the empty list; the plus at the top makes the others. */
@Composable
fun FirstStep(
    text: String,
    onClick: () -> Unit,
) {
    Box(Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 8.dp), Alignment.Center) {
        Button(onClick, Modifier.heightIn(min = 52.dp)) { Text(text, textAlign = TextAlign.Center) }
    }
}

/** A switch with its [title] and what it means, and the [details] there are to choose while it is on. */
@Composable
internal fun Toggle(
    title: String,
    on: Boolean,
    onChange: (Boolean) -> Unit,
    enabled: Boolean = true,
    text: String? = null,
    details: @Composable ColumnScope.() -> Unit = {},
) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            Modifier
                .fillMaxWidth()
                .toggleable(on, enabled, Role.Switch, onValueChange = onChange)
                .heightIn(min = 48.dp),
            Arrangement.spacedBy(16.dp),
            Alignment.CenterVertically,
        ) {
            Column(Modifier.weight(1f)) {
                Text(title, style = MaterialTheme.typography.titleMedium)
                text?.let {
                    Text(
                        it,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                }
            }
            Switch(on, onCheckedChange = null, enabled = enabled)
        }
        if (on) details()
    }
}

@Composable
fun Progress() {
    val waiting = stringResource(R.string.waiting)
    CircularProgressIndicator(
        Modifier.size(22.dp).semantics { contentDescription = waiting },
        strokeWidth = 2.dp,
    )
}

/** Read out as soon as it appears. */
fun Modifier.announced(): Modifier = semantics { liveRegion = LiveRegionMode.Polite }
