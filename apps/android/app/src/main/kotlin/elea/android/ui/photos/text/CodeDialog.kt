package elea.android.ui.photos.text

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.engine.CodeText

/** What a QR code says. Whoever made the code chose it, so it is shown in full before anything is opened. */
@Composable
internal fun CodeDialog(
    code: String,
    actions: TextActions,
    onDismiss: () -> Unit,
) {
    val said = remember(code) { CodeText.of(code) }
    val address = said.address
    val copy = {
        actions.copy(address?.href ?: code)
        onDismiss()
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.viewer_code)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(12.dp)) {
                Text(
                    if (address == null) {
                        stringResource(R.string.viewer_code_text)
                    } else {
                        stringResource(R.string.viewer_code_address, address.host)
                    },
                )
                Surface(
                    Modifier.fillMaxWidth(),
                    shape = MaterialTheme.shapes.medium,
                    color = MaterialTheme.colorScheme.surfaceContainerHighest,
                ) {
                    val strong = MaterialTheme.colorScheme.onSurface
                    val mark = MaterialTheme.colorScheme.secondaryContainer
                    val onMark = MaterialTheme.colorScheme.onSecondaryContainer
                    Text(
                        address?.withHostSetOff(strong) ?: said.pieces.withHiddenSetOff(strong, mark, onMark),
                        Modifier.padding(12.dp),
                        style =
                            MaterialTheme.typography.bodyMedium.copy(
                                textDirection = if (address == null) TextDirection.Content else TextDirection.Ltr,
                            ),
                    )
                }
                if (address?.isForeign == true) Text(stringResource(R.string.viewer_code_foreign))
            }
        },
        confirmButton = {
            if (address == null) {
                TextButton(copy) { Text(stringResource(android.R.string.copy)) }
            } else {
                TextButton({
                    actions.open(address)
                    onDismiss()
                }) { Text(stringResource(R.string.viewer_code_open)) }
            }
        },
        dismissButton = {
            if (address == null) {
                TextButton(onDismiss) { Text(stringResource(R.string.viewer_close)) }
            } else {
                TextButton(copy) { Text(stringResource(android.R.string.copy)) }
            }
        },
    )
}

private fun CodeText.Address.withHostSetOff(strong: Color): AnnotatedString =
    buildAnnotatedString {
        append(before)
        withStyle(SpanStyle(strong, fontWeight = FontWeight.Bold)) { append(host) }
        append(after)
    }

private fun List<CodeText.Piece>.withHiddenSetOff(
    strong: Color,
    mark: Color,
    onMark: Color,
): AnnotatedString =
    buildAnnotatedString {
        this@withHiddenSetOff.forEach { piece ->
            // Thin spaces keep it off the letters beside it.
            if (piece.isHidden) {
                withStyle(SpanStyle(onMark, background = mark)) { append("\u2009${piece.text}\u2009") }
            } else {
                withStyle(SpanStyle(strong)) { append(piece.text) }
            }
        }
    }
