package elea.android.ui.photos.viewer

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.announced
import elea.android.ui.photos.Labels
import elea.store.Asset
import elea.store.Library
import elea.store.MAX_CAPTION
import elea.store.captionOf
import kotlinx.coroutines.launch

/** The caption of an [asset], and a way to change it. */
@Composable
internal fun Caption(
    asset: Asset,
    library: Library,
    labels: Labels,
) {
    val scope = rememberCoroutineScope()
    var edits by rememberSaveable(asset.key) { mutableStateOf(false) }
    val caption = asset.caption
    if (caption == null) {
        OutlinedButton({ edits = true }) {
            EleaIcon(R.drawable.lucide_pencil, null, size = 18.dp)
            Text(stringResource(R.string.caption_add), Modifier.padding(start = 8.dp))
        }
    } else {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Text(caption, Modifier.weight(1f), style = MaterialTheme.typography.bodyLarge)
            IconAction(R.drawable.lucide_pencil, stringResource(R.string.caption_edit)) { edits = true }
        }
    }
    if (edits) {
        CaptionDialog(
            caption.orEmpty(),
            labels,
            onSave = {
                edits = false
                if (it != caption.orEmpty()) scope.launch { library.setCaption(asset.key, it) }
            },
            onDismiss = { edits = false },
        )
    }
}

@Composable
private fun CaptionDialog(
    initial: String,
    labels: Labels,
    onSave: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    val typed = rememberTextFieldState(initial)
    val focus = remember { FocusRequester() }
    val caption = captionOf(typed.text)
    val length = lengthOf(caption)
    val tooLong = length > MAX_CAPTION
    LaunchedEffect(focus) { focus.requestFocus() }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(if (initial.isEmpty()) R.string.caption_add else R.string.caption_edit)) },
        text = {
            OutlinedTextField(
                typed,
                Modifier.fillMaxWidth().focusRequester(focus),
                label = { Text(stringResource(R.string.caption)) },
                supportingText = {
                    val most = labels.number(MAX_CAPTION)
                    if (tooLong) {
                        Text(stringResource(R.string.caption_too_long, most), Modifier.announced())
                    } else {
                        Text(stringResource(R.string.caption_length, labels.number(length), most))
                    }
                },
                isError = tooLong,
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences),
                lineLimits = TextFieldLineLimits.MultiLine(minHeightInLines = 3, maxHeightInLines = 8),
                shape = MaterialTheme.shapes.large,
            )
        },
        confirmButton = {
            TextButton({ onSave(caption) }, enabled = !tooLong) { Text(stringResource(R.string.save)) }
        },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.cancel)) } },
    )
}

/** Its characters as the server counts them, which is as Unicode does. */
private fun lengthOf(caption: String): Int = caption.codePointCount(0, caption.length)
