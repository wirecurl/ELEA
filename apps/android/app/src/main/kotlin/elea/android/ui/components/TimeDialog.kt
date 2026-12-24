package elea.android.ui.components

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimeInput
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import elea.android.R
import java.time.LocalTime

/** Below this the clock face does not fit into a dialog, but fields for the numbers do. */
private val LowWindow = 560.dp

/** Asks for a time of day, on a clock face or typed. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun TimeDialog(
    title: String,
    time: LocalTime,
    is24Hours: Boolean,
    onPick: (LocalTime) -> Unit,
    onDismiss: () -> Unit,
) {
    val isLow = LocalWindowInfo.current.containerDpSize.height < LowWindow
    var types by rememberSaveable { mutableStateOf(isLow) }
    val state = rememberTimePickerState(time.hour, time.minute, is24Hours)
    // Material's own dialog for it squeezes its buttons at large text; this one puts them below each other.
    AlertDialog(
        onDismissRequest = onDismiss,
        confirmButton = {
            TextButton(
                {
                    onPick(LocalTime.of(state.hour, state.minute))
                    onDismiss()
                },
            ) { Text(stringResource(R.string.done)) }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
        title = {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text(title, Modifier.weight(1f))
                if (!isLow) {
                    if (types) {
                        IconAction(R.drawable.lucide_clock, stringResource(R.string.correct_time_dial)) {
                            types = false
                        }
                    } else {
                        IconAction(R.drawable.lucide_keyboard, stringResource(R.string.correct_time_type)) {
                            types = true
                        }
                    }
                }
            }
        },
        text = {
            Box(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()), Alignment.Center) {
                if (types) TimeInput(state) else TimePicker(state)
            }
        },
    )
}
