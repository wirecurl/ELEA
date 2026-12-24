package elea.android.ui.components

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import elea.android.R

/** How much Material leaves of what cannot be used. */
private const val DISABLED = 0.38f

/** [value] is what is stored, [label] the translated text. */
data class Choice<T>(
    val value: T,
    val label: String,
    /** What it means, where the label alone does not say it. */
    val detail: String? = null,
    val canBeChosen: Boolean = true,
)

/** Asks for one of [choices]; choosing one closes the dialog. */
@Composable
fun <T> ChoiceDialog(
    title: String,
    choices: List<Choice<T>>,
    current: T,
    onChoose: (T) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
        title = { Text(title) },
        text = {
            ChoiceRows(choices, current, Modifier.verticalScroll(rememberScrollState())) {
                onChoose(it)
                onDismiss()
            }
        },
    )
}

/** The [choices] one below the other, of which one can be the [current] one. */
@Composable
fun <T> ChoiceRows(
    choices: List<Choice<T>>,
    current: T?,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onChoose: (T) -> Unit,
) {
    Column(modifier.selectableGroup()) {
        choices.forEach { choice ->
            val offered = enabled && choice.canBeChosen
            Row(
                Modifier
                    .selectable(choice.value == current, offered, Role.RadioButton) { onChoose(choice.value) }
                    .fillMaxWidth()
                    .heightIn(min = 48.dp)
                    .padding(vertical = if (choice.detail == null) 0.dp else 8.dp),
                Arrangement.spacedBy(16.dp),
                Alignment.CenterVertically,
            ) {
                RadioButton(choice.value == current, onClick = null, enabled = offered)
                Column(if (choice.canBeChosen) Modifier else Modifier.alpha(DISABLED)) {
                    Text(
                        choice.label,
                        color = MaterialTheme.colorScheme.onSurface,
                        style = MaterialTheme.typography.bodyLarge,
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
        }
    }
}
