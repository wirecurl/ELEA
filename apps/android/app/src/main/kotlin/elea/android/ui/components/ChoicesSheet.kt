package elea.android.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.Button
import androidx.compose.material3.Checkbox
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.people.plain
import kotlinx.coroutines.launch

/** What a [ChoicesSheet] says. */
@Immutable
internal class ChoicesTexts(
    val title: String,
    val about: String,
    /** In place of [about] when no more can be chosen. */
    val full: String,
    /** In place of [about] when there is nothing to choose from. */
    val none: String,
    /** The label of the field that leaves only those with what is typed in it. */
    val field: String,
    /** When that leaves none. */
    val empty: String,
    val confirm: String,
)

/** Whether [text] is in the label, in small or capital letters, with accents or without. */
internal fun Choice<*>.isLabelled(text: String): Boolean = plain(text) in plain(label)

/**
 * Asks for up to [most] of some choices, all at once, at first [current]. What there is to choose may depend on what is
 * chosen: [choices] tells, the same function as long as it tells the same. What is typed leaves those that [matches]
 * says. Values are kept as the page is, so they have to be of a kind that can be.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun <T : Any> ChoicesSheet(
    texts: ChoicesTexts,
    choices: (chosen: List<T>) -> List<Choice<T>>,
    current: List<T>,
    most: Int,
    onChoose: (List<T>) -> Unit,
    onDismiss: () -> Unit,
    matches: (Choice<T>, String) -> Boolean = Choice<T>::isLabelled,
    leading: (@Composable (T) -> Unit)? = null,
) {
    val sheet = rememberModalBottomSheetState(skipPartiallyExpanded = true)
    val scope = rememberCoroutineScope()
    val field = rememberTextFieldState()
    var chosen by rememberSaveable { mutableStateOf(current) }
    val all = remember(choices, chosen) { choices(chosen) }
    val text = field.text.toString()
    val shown = all.filter { matches(it, text) }
    val isFull = chosen.size >= most
    val done = {
        onChoose(chosen)
        scope.launch { sheet.hide() }.invokeOnCompletion { onDismiss() }
        Unit
    }
    ModalBottomSheet(onDismiss, sheetState = sheet, containerColor = MaterialTheme.colorScheme.surfaceContainer) {
        BoxWithConstraints {
            // A phone held sideways has no room for the button beside the keyboard: it scrolls with the rest.
            val cramped = maxHeight < 320.dp
            val button: @Composable () -> Unit = {
                Button(
                    done,
                    Modifier.fillMaxWidth().padding(horizontal = 24.dp, vertical = 12.dp).heightIn(min = 52.dp),
                ) { Text(texts.confirm) }
            }
            Column {
                LazyColumn(Modifier.weight(1f, fill = false)) {
                    item {
                        Column(Modifier.padding(horizontal = 24.dp), Arrangement.spacedBy(4.dp)) {
                            Text(
                                texts.title,
                                Modifier.semantics { heading() },
                                style = MaterialTheme.typography.titleLarge,
                            )
                            Text(
                                if (all.isEmpty()) {
                                    texts.none
                                } else if (isFull) {
                                    texts.full
                                } else {
                                    texts.about
                                },
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.bodyMedium,
                            )
                            if (all.isNotEmpty()) {
                                OutlinedTextField(
                                    field,
                                    Modifier.fillMaxWidth().padding(vertical = 8.dp),
                                    label = { Text(texts.field) },
                                    leadingIcon = { EleaIcon(R.drawable.lucide_search, null) },
                                    lineLimits = TextFieldLineLimits.SingleLine,
                                    shape = MaterialTheme.shapes.large,
                                )
                            }
                        }
                    }
                    items(shown, key = { it.value }) { choice ->
                        val isChosen = choice.value in chosen
                        ChoiceToCheck(choice, isChosen, enabled = isChosen || !isFull, leading) {
                            chosen = if (isChosen) chosen - choice.value else chosen + choice.value
                        }
                    }
                    if (shown.isEmpty() && all.isNotEmpty()) {
                        item {
                            Text(
                                texts.empty,
                                Modifier.padding(horizontal = 24.dp, vertical = 16.dp),
                                color = MaterialTheme.colorScheme.onSurfaceVariant,
                                style = MaterialTheme.typography.bodyLarge,
                            )
                        }
                    }
                    if (cramped) item { button() }
                }
                if (!cramped) button()
            }
        }
    }
}

@Composable
private fun <T : Any> ChoiceToCheck(
    choice: Choice<T>,
    chosen: Boolean,
    enabled: Boolean,
    leading: (@Composable (T) -> Unit)?,
    onToggle: () -> Unit,
) = Row(
    Modifier
        .fillMaxWidth()
        .toggleable(chosen, enabled, Role.Checkbox) { onToggle() }
        .heightIn(min = 60.dp)
        .padding(horizontal = 24.dp, vertical = 6.dp),
    Arrangement.spacedBy(16.dp),
    Alignment.CenterVertically,
) {
    Checkbox(chosen, onCheckedChange = null, enabled = enabled)
    leading?.invoke(choice.value)
    Column {
        Text(
            choice.label,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.titleMedium,
        )
        choice.detail?.let {
            Text(
                it,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}
