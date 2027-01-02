package elea.android.ui.components

import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenu
import androidx.compose.material3.ExposedDropdownMenuAnchorType
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R

/** A field that opens a menu of its [choices], of which one is the [current] one. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun <T> Dropdown(
    label: String,
    choices: List<Choice<T>>,
    current: T,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    onChoose: (T) -> Unit,
) {
    var isOpen by remember { mutableStateOf(false) }
    ExposedDropdownMenuBox(isOpen, onExpandedChange = { isOpen = it && enabled }, modifier) {
        OutlinedTextField(
            choices.find { it.value == current }?.label.orEmpty(),
            onValueChange = {},
            Modifier.fillMaxWidth().menuAnchor(ExposedDropdownMenuAnchorType.PrimaryNotEditable, enabled),
            enabled = enabled,
            readOnly = true,
            label = { Text(label) },
            trailingIcon = { EleaIcon(R.drawable.lucide_chevron_down, null) },
            singleLine = true,
            shape = MaterialTheme.shapes.large,
        )
        ExposedDropdownMenu(isOpen, onDismissRequest = { isOpen = false }) {
            choices.forEach { choice ->
                DropdownMenuItem(
                    text = { Text(choice.label, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    onClick = {
                        isOpen = false
                        onChoose(choice.value)
                    },
                    trailingIcon = {
                        if (choice.value == current) EleaIcon(R.drawable.lucide_check, null, size = 20.dp)
                    },
                )
            }
        }
    }
}
