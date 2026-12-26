package elea.android.ui.corrections

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Checkbox
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.store.Library
import elea.store.PhotoContent
import kotlinx.coroutines.flow.first

@get:StringRes
internal val PhotoContent.label: Int
    get() =
        when (this) {
            PhotoContent.DOCUMENT -> R.string.content_document
            PhotoContent.RECEIPT -> R.string.content_receipt
            PhotoContent.HANDWRITING -> R.string.content_handwriting
            PhotoContent.ILLUSTRATION -> R.string.content_illustration
        }

/** Corrects what a photo was recognised as. */
@Composable
internal fun ContentsSheet(
    question: CorrectionQuestion.Contents,
    library: Library,
    edits: CorrectionEdits,
) {
    LaunchedEffect(question, library) {
        if (question.before != null) return@LaunchedEffect
        // The photo may be gone meanwhile.
        when (val contents = library.asset(question.key).first()?.contents) {
            null -> edits.dismiss()
            else -> question.begin(contents)
        }
    }
    val before = question.before ?: return
    CorrectionSheet(
        stringResource(R.string.content_title),
        stringResource(R.string.content_description),
        edits,
        canSave = question.shown != before,
        onSave = { edits.recognise(question.key, question.shown) },
    ) {
        Column {
            PhotoContent.entries.forEach { content ->
                val isShown = content in question.shown
                Row(
                    Modifier
                        .fillMaxWidth()
                        .toggleable(isShown, role = Role.Checkbox) {
                            question.shown = if (it) question.shown + content else question.shown - content
                        }.heightIn(min = 56.dp),
                    Arrangement.spacedBy(16.dp),
                    Alignment.CenterVertically,
                ) {
                    Checkbox(isShown, onCheckedChange = null)
                    Text(stringResource(content.label), style = MaterialTheme.typography.bodyLarge)
                }
            }
        }
    }
}
