package elea.android.ui.guests

import android.graphics.Bitmap
import android.graphics.Paint
import android.graphics.RectF
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.times
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.photos.OnScrim
import elea.android.ui.photos.Scrim
import elea.android.ui.photos.formatDuration
import elea.store.GuestFile
import elea.store.GuestFileState

private val Inset = 6.dp

/**
 * A file of a guest in the grid. [isPicked] is null while nothing is, and [note] what there is to say of it. The [image]
 * is read while drawing, so that one that arrives lays out nothing.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun GuestTile(
    file: GuestFile,
    name: String,
    note: String?,
    isPicked: Boolean?,
    image: () -> Bitmap?,
    onPick: () -> Unit,
    onOpen: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val empty = MaterialTheme.colorScheme.surfaceContainerHigh
    Box(
        modifier
            .aspectRatio(1f)
            .drawBehind { image()?.let { cropped(it) } ?: drawRect(empty) }
            .combinedClickable(
                onLongClickLabel = stringResource(R.string.guests_pick),
                onLongClick = onPick,
                onClick = if (isPicked == null) onOpen else onPick,
            ).semantics(mergeDescendants = true) {
                contentDescription = name
                isPicked?.let { selected = it }
            },
    ) {
        if (file.state == GuestFileState.READY) {
            Foot(note, file.durationMs?.takeIf { file.isVideo }?.let(::formatDuration))
        } else {
            Missing(file.state, note.orEmpty())
        }
        if (isPicked != null) Mark(isPicked)
    }
}

/** The middle of [image] as large as the tile. */
private fun DrawScope.cropped(image: Bitmap) {
    val whole = Size(image.width.toFloat(), image.height.toFloat())
    val shown = whole * ContentScale.Crop.computeScaleFactor(whole, size)
    val place = Rect(size.center - shown.center, shown)
    clipRect {
        drawContext.canvas.nativeCanvas
            .drawBitmap(image, null, RectF(place.left, place.top, place.right, place.bottom), smooth)
    }
}

private val smooth = Paint(Paint.FILTER_BITMAP_FLAG)

/** Of a video its [length], and beside that what there is to say. */
@Composable
private fun BoxScope.Foot(
    note: String?,
    length: String?,
) {
    val style = MaterialTheme.typography.labelSmall.copy(color = OnScrim, fontWeight = FontWeight.SemiBold)
    if (note != null) {
        Text(
            listOfNotNull(length, note).joinToString(" · "),
            Modifier
                .align(Alignment.BottomStart)
                .fillMaxWidth()
                .background(Brush.verticalGradient(listOf(Color.Transparent, Scrim)))
                .padding(start = Inset, top = Inset * 3, end = Inset, bottom = Inset)
                .clearAndSetSemantics {},
            maxLines = 3,
            overflow = TextOverflow.Ellipsis,
            style = style,
        )
    } else if (length != null) {
        Text(
            length,
            Modifier
                .align(Alignment.BottomEnd)
                .padding(Inset)
                .background(Scrim, RoundedCornerShape(4.dp))
                .padding(horizontal = 4.dp, vertical = 1.dp)
                .clearAndSetSemantics {},
            style = style,
        )
    }
}

/** What stands in place of the picture that a file has not yet, or never will. */
@Composable
private fun BoxScope.Missing(
    state: GuestFileState,
    note: String,
) {
    val quiet = MaterialTheme.colorScheme.onSurfaceVariant
    Column(
        Modifier.align(Alignment.Center).padding(Inset).clearAndSetSemantics {},
        Arrangement.spacedBy(4.dp),
        Alignment.CenterHorizontally,
    ) {
        val checks = state == GuestFileState.CHECKING
        val icon = if (checks) R.drawable.lucide_hourglass else R.drawable.lucide_circle_exclamation_point
        EleaIcon(icon, null, size = 20.dp, tint = quiet)
        Text(
            note,
            color = quiet,
            maxLines = 2,
            overflow = TextOverflow.Ellipsis,
            textAlign = TextAlign.Center,
            style = MaterialTheme.typography.labelMedium,
        )
    }
}

@Composable
private fun BoxScope.Mark(isPicked: Boolean) {
    val colours = MaterialTheme.colorScheme
    if (isPicked) {
        Box(Modifier.matchParentSize().background(colours.primary.copy(alpha = 0.2f)).border(3.dp, colours.primary))
    }
    val circle = Modifier.align(Alignment.TopStart).padding(Inset).size(24.dp)
    if (isPicked) {
        Box(circle.background(colours.primary, CircleShape), Alignment.Center) {
            EleaIcon(R.drawable.lucide_check, null, size = 16.dp, tint = colours.onPrimary)
        }
    } else {
        Box(circle.background(Scrim.copy(alpha = 0.3f), CircleShape).border(2.dp, OnScrim, CircleShape))
    }
}
