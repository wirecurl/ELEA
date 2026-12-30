package elea.android.ui.photos.copies

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.albums.Chips
import elea.android.ui.components.Choice
import elea.android.ui.components.FormSheet
import elea.android.ui.components.Toggle
import elea.android.ui.components.announced
import elea.android.ui.photos.Labels
import elea.store.CopyWish
import elea.store.LONGEST_COPY_TEXT
import elea.store.Library

/** The sizes a server knows beside the full one, by the pixels of the longer side. */
private val SIDES = listOf(2048, 4096)

/** What is wrong with a [text] to write on photos; null when nothing is. */
internal fun textProblem(text: String): Int? {
    val length = text.trim().let { it.codePointCount(0, it.length) }
    return when {
        length == 0 -> R.string.copies_text_missing
        length > LONGEST_COPY_TEXT -> R.string.copies_text_long
        else -> null
    }
}

/** Asks how the copies are to be. What applies only to videos or Live Photos is said only when there are any. */
@Composable
internal fun CopiesSheet(
    asking: Copying.State.Asking,
    library: Library,
    labels: Labels,
    onOrder: (CopyWish) -> Unit,
    onDismiss: () -> Unit,
) {
    val (subject, last, wish) = Triple(asking.subject, asking.last, asking.wish)
    val lastSide = last.longestSide?.let { side -> side.takeIf { it in SIDES } ?: SIDES.first() }
    var side by rememberSaveable { mutableStateOf(lastSide) }
    // Not as it was the last time: whoever does not think of it gives no place away.
    var keepsPlace by rememberSaveable { mutableStateOf(wish?.keepsPlace == true) }
    var writes by rememberSaveable { mutableStateOf(wish?.text != null) }
    val field = rememberTextFieldState(last.text)
    var tried by rememberSaveable { mutableStateOf(false) }
    val photo = versionedPhoto(subject, library)
    var ticked by rememberSaveable { mutableStateOf<List<String>?>(null) }
    val versions =
        photo?.let {
            val states = remember(it) { statesToCopy(it) }
            val before = remember(states) { CopiedVersions.keysOf(states, wish?.versions.orEmpty()) }
            CopiedVersions.of(states, ticked ?: before)
        }
    val count = versions?.ticked?.size ?: subject.count
    val error = if (writes) textProblem(field.text.toString()) else null
    val submit = {
        tried = true
        if (error == null) {
            onOrder(
                CopyWish(
                    side,
                    keepsPlace,
                    field.text
                        .trim()
                        .toString()
                        .takeIf { writes },
                    versions?.toOrder.orEmpty(),
                ),
            )
        }
    }
    val isOfText = asking.problem == Copying.Problem.TEXT_NOT_DRAWN
    FormSheet(
        labels.count(R.plurals.copies_title, count),
        stringResource(R.string.copies_description),
        stringResource(R.string.action_send),
        enabled = count > 0,
        busy = asking.isOrdering,
        failure = asking.problem?.takeUnless { isOfText }?.text(side == null, count, labels),
        submit,
        onDismiss,
    ) {
        if (photo != null && versions != null) VersionChoice(photo, versions, library) { ticked = it }
        Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            Text(
                stringResource(R.string.copies_size),
                Modifier.semantics { heading() },
                style = MaterialTheme.typography.titleMedium,
            )
            Chips(sizes(subject, lastSide, labels), side) { side = it }
            if (subject.videos > 0 && side != null) {
                Note(if (subject.isOnlyVideos) R.string.copies_video_light else R.string.copies_videos_light)
            }
            if (subject.livePhotos > 0) Note(R.string.copies_live_photos)
        }
        Toggle(
            stringResource(R.string.copies_place),
            keepsPlace,
            { keepsPlace = it },
            text = stringResource(R.string.copies_place_hint),
        )
        if (!subject.isOnlyVideos) {
            val hint = if (subject.videos > 0) R.string.copies_text_hint_videos else R.string.copies_text_hint
            Toggle(stringResource(R.string.copies_text), writes, { writes = it }, text = stringResource(hint)) {
                TextToWrite(
                    field,
                    error.takeIf { tried } ?: R.string.copies_text_not_drawn.takeIf { isOfText },
                    submit,
                )
            }
        }
        Text(
            labels.count(R.plurals.copies_names, count),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

/** For videos alone there is only their light version beside the full size, whichever side was chosen for photos. */
@Composable
private fun sizes(
    subject: CopySubject,
    last: Int?,
    labels: Labels,
): List<Choice<Int?>> {
    val smaller =
        if (subject.isOnlyVideos) {
            listOf(Choice<Int?>(last ?: SIDES.first(), stringResource(R.string.copies_side_light)))
        } else {
            SIDES.map { Choice<Int?>(it, stringResource(R.string.copies_side, "$it")) }
        }
    return smaller + Choice<Int?>(null, stringResource(R.string.copies_side_full))
}

@Composable
private fun Note(text: Int) =
    Text(
        stringResource(text),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodyMedium,
    )

@Composable
private fun TextToWrite(
    field: TextFieldState,
    error: Int?,
    onSubmit: () -> Unit,
) = OutlinedTextField(
    field,
    Modifier.fillMaxWidth(),
    label = { Text(stringResource(R.string.copies_text_label)) },
    supportingText = error?.let { { Text(stringResource(it), Modifier.announced()) } },
    isError = error != null,
    keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences, imeAction = ImeAction.Done),
    onKeyboardAction = { onSubmit() },
    lineLimits = TextFieldLineLimits.SingleLine,
    shape = MaterialTheme.shapes.large,
)
