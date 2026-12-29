package elea.android.ui.photos.edit

import androidx.activity.compose.PredictiveBackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.paneTitle
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import kotlin.coroutines.cancellation.CancellationException
import kotlin.math.max

/**
 * An editor over everything else, called [title], whose [content] moves it from 0 to 1 with a finger on its way back.
 */
@Composable
internal fun EditorFrame(
    title: String,
    content: @Composable (onBack: (Float) -> Unit) -> Unit,
) {
    var back by remember { mutableFloatStateOf(0f) }
    Surface(
        Modifier
            .fillMaxSize()
            .graphicsLayer {
                val scale = 1 - 0.1f * back
                scaleX = scale
                scaleY = scale
                alpha = 1 - 0.5f * back
            }.semantics { paneTitle = title },
        color = MaterialTheme.colorScheme.background,
    ) { content { back = it } }
}

/** Saving goes on while the phone is turned, and the editor that comes back must know it when it is done. */
@Composable
internal fun CloseOnceSaved(
    edits: PhotoEdits,
    onClose: () -> Unit,
) {
    val before = retain { edits.saves }
    LaunchedEffect(edits.saves) { if (edits.saves != before) onClose() }
}

/** Follows the finger on its way back with [onMove], from 0 to 1, and ends with [onBack] unless that is called off. */
@Composable
internal fun FollowBack(
    onMove: (Float) -> Unit,
    onBack: () -> Unit,
) = PredictiveBackHandler { events ->
    try {
        events.collect { onMove(it.progress) }
        onBack()
    } catch (e: CancellationException) {
        onMove(0f)
        throw e
    }
}

/** The main step of an editor. */
@Composable
internal fun SaveButton(
    canSave: Boolean,
    isSaving: Boolean,
    onSave: () -> Unit,
) {
    // With less at the sides than usual, all of the bar has room in one line on a narrow phone, in German too.
    val sides = PaddingValues(horizontal = 16.dp, vertical = 8.dp)
    Button(onSave, Modifier.padding(end = 8.dp), enabled = canSave, contentPadding = sides) {
        if (isSaving) {
            CircularProgressIndicator(Modifier.size(18.dp), LocalContentColor.current, 2.dp)
        } else {
            Text(stringResource(R.string.save), maxLines = 1)
        }
    }
}

/** What closes, the tools and what saves in one line. Where that is too narrow, the tools get the one below. */
@Composable
internal fun BarLayout(
    modifier: Modifier,
    content: @Composable () -> Unit,
) = Layout(content, modifier) { parts, room ->
    val (close, tools, save) = parts.map { it.measure(room.copy(minWidth = 0, minHeight = 0)) }
    val width = room.maxWidth
    val top = max(close.height, save.height)
    val fits = close.width + tools.width + save.width <= width
    layout(width, if (fits) max(top, tools.height) else top + tools.height) {
        val line = if (fits) max(top, tools.height) else top
        close.placeRelative(0, (line - close.height) / 2)
        save.placeRelative(width - save.width, (line - save.height) / 2)
        if (fits) {
            val space = width - close.width - tools.width - save.width
            tools.placeRelative(close.width + space / 2, (line - tools.height) / 2)
        } else {
            tools.placeRelative((width - tools.width) / 2, line)
        }
    }
}

@Composable
internal fun DiscardDialog(
    text: String,
    onDiscard: () -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.edit_discard_title)) },
        text = { Text(text) },
        confirmButton = { TextButton(onDiscard) { Text(stringResource(R.string.edit_discard)) } },
        dismissButton = { TextButton(onDismiss) { Text(stringResource(R.string.edit_go_on)) } },
    )
}
