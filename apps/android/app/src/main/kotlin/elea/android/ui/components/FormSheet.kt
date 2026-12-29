package elea.android.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** The room a button needs beside what it is for; with less, such as beside a keyboard, it scrolls with the rest. */
private val Cramped = 420.dp

/**
 * A sheet with fields, and with the button that says what it does. What went wrong is told as [failure]. It cannot be
 * closed while it [stays]. With [fills] it is as high as it can be from the start, so that nothing moves away from the
 * finger when there is more in it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun FormSheet(
    title: String,
    description: String,
    action: String,
    enabled: Boolean,
    busy: Boolean,
    failure: String?,
    onSubmit: () -> Unit,
    onDismiss: () -> Unit,
    stays: Boolean = false,
    fills: Boolean = false,
    content: @Composable ColumnScope.() -> Unit,
) {
    val staysNow by rememberUpdatedState(stays)
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true, confirmValueChange = { !staysNow })
    ModalBottomSheet(onDismiss, sheetState = sheet, containerColor = MaterialTheme.colorScheme.surfaceContainer) {
        BoxWithConstraints {
            val cramped = maxHeight < Cramped
            val button: @Composable () -> Unit = { MainButton(action, enabled, busy, onSubmit) }
            Column {
                Column(
                    Modifier
                        .weight(1f, fill = fills)
                        .verticalScroll(rememberScrollState())
                        .padding(horizontal = 24.dp)
                        .padding(bottom = 12.dp),
                    Arrangement.spacedBy(16.dp),
                ) {
                    Text(title, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleLarge)
                    Text(
                        description,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    content()
                    failure?.let { Text(it, Modifier.announced(), color = MaterialTheme.colorScheme.error) }
                    if (cramped) button()
                }
                if (!cramped) Column(Modifier.padding(horizontal = 24.dp, vertical = 12.dp)) { button() }
            }
        }
    }
}
