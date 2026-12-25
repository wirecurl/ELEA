package elea.android.ui.components

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import kotlinx.coroutines.launch

/**
 * Asks for one of [choices]. Where they are too many to look through, what is typed under the label [field] leaves those
 * that [matches] says, or the text [empty]. With the label [none] there may be no choice.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun <T : Any> ChoiceSheet(
    title: String,
    field: String?,
    empty: String?,
    choices: List<Choice<T>>,
    current: T?,
    none: String?,
    onChoose: (T?) -> Unit,
    onDismiss: () -> Unit,
    matches: (Choice<T>, String) -> Boolean = { choice, text -> choice.label.contains(text, ignoreCase = true) },
) {
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val typed = rememberTextFieldState()
    val text = typed.text.trim().toString()
    val shown = choices.filter { matches(it, text) }
    val list = rememberLazyListState(choices.indexOfFirst { it.value == current }.coerceAtLeast(0))
    val choose = { choice: T? ->
        onChoose(choice)
        scope.launch { sheet.hide() }.invokeOnCompletion { onDismiss() }
        Unit
    }
    ModalBottomSheet(onDismiss, sheetState = sheet, containerColor = MaterialTheme.colorScheme.surfaceContainer) {
        Text(
            title,
            Modifier.padding(start = 24.dp, end = 24.dp, bottom = 12.dp).semantics { heading() },
            style = MaterialTheme.typography.titleLarge,
        )
        if (field != null) {
            OutlinedTextField(
                typed,
                Modifier.fillMaxWidth().padding(start = 24.dp, end = 24.dp, bottom = 12.dp),
                label = { Text(field) },
                leadingIcon = { EleaIcon(R.drawable.lucide_search, null) },
                lineLimits = TextFieldLineLimits.SingleLine,
            )
        }
        LazyColumn(Modifier.weight(1f, fill = false).selectableGroup(), list) {
            if (none != null && text.isEmpty()) {
                item { ChoiceRow(none, current == null) { choose(null) } }
            }
            items(shown, key = { it.value }) { ChoiceRow(it.label, it.value == current) { choose(it.value) } }
            if (shown.isEmpty() && empty != null) {
                item {
                    Text(
                        empty,
                        Modifier.padding(horizontal = 24.dp, vertical = 16.dp),
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        style = MaterialTheme.typography.bodyLarge,
                    )
                }
            }
        }
    }
}

@Composable
private fun ChoiceRow(
    label: String,
    chosen: Boolean,
    onClick: () -> Unit,
) = ListItem(
    headlineContent = { Text(label) },
    Modifier.selectable(chosen, role = Role.RadioButton, onClick = onClick).padding(horizontal = 8.dp),
    leadingContent = { RadioButton(chosen, onClick = null) },
    colors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
)
