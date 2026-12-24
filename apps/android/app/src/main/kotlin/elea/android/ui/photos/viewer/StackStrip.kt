package elea.android.ui.photos.viewer

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.IconAction
import elea.android.ui.photos.FloatingBar
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.Labels
import elea.android.ui.photos.OnScrim
import elea.android.ui.photos.Scrim
import elea.android.ui.photos.Wanted
import elea.android.ui.photos.placeholder
import elea.store.Stack
import elea.store.Timeline
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first

private val THUMBNAIL = 44.dp

/** The photos of a [stack] to go through, and a way to make the one shown its key photo. */
@Composable
internal fun StackStrip(
    stack: Stack,
    images: ImageLoader<Bitmap>,
    labels: Labels,
    onShow: (Long) -> Unit,
    onMakeKeyPhoto: () -> Unit,
) {
    FloatingBar {
        Thumbnails(stack, images, labels, onShow)
        if (stack.current != stack.keyPhoto) {
            IconAction(R.drawable.lucide_pin, stringResource(R.string.viewer_make_key_photo), onClick = onMakeKeyPhoto)
        }
    }
}

@Composable
private fun RowScope.Thumbnails(
    stack: Stack,
    images: ImageLoader<Bitmap>,
    labels: Labels,
    onShow: (Long) -> Unit,
) {
    val photos by rememberUpdatedState(stack.photos)
    val current = photos.indexOf(stack.current)
    val list = rememberLazyListState(current.coerceAtLeast(0))
    val pixels = with(LocalDensity.current) { THUMBNAIL.roundToPx() }
    LaunchedEffect(images, list, pixels) {
        val inView = snapshotFlow { list.layoutInfo.visibleItemsInfo.map { it.index } }
        combine(inView, snapshotFlow { photos }, ::Pair).collect { (indices, photos) ->
            val known = indices.filter { it < photos.size }
            images.want(
                Wanted(
                    LongArray(known.size) { photos.key(known[it]) },
                    IntArray(known.size) { photos.version(known[it]) },
                    pixels,
                ),
                fetch = true,
            )
        }
    }
    LaunchedEffect(current) {
        if (current < 0) return@LaunchedEffect
        val layout = snapshotFlow { list.layoutInfo }.first { it.visibleItemsInfo.isNotEmpty() }
        val item = layout.visibleItemsInfo.firstOrNull { it.index == current }
        val fits = item != null && item.offset >= 0 && item.offset + item.size <= layout.viewportEndOffset
        if (!fits) list.animateScrollToItem(current, -(layout.viewportSize.width - pixels) / 2)
    }
    val label = labels.count(R.plurals.viewer_stack, photos.size)
    LazyRow(
        Modifier.weight(1f, fill = false).semantics { contentDescription = label }.selectableGroup(),
        list,
        PaddingValues(horizontal = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        items(photos.size, photos::key) { index ->
            val key = photos.key(index)
            Thumbnail(
                photos,
                index,
                images.arrivals.let { _ -> images[key] },
                isShown = key == stack.current,
                isKeyPhoto = key == stack.keyPhoto,
                labels,
            ) { onShow(key) }
        }
    }
}

@Composable
private fun Thumbnail(
    photos: Timeline,
    index: Int,
    image: Bitmap?,
    isShown: Boolean,
    isKeyPhoto: Boolean,
    labels: Labels,
    onShow: () -> Unit,
) {
    val colours = MaterialTheme.colorScheme
    val shape = MaterialTheme.shapes.small
    val position =
        stringResource(R.string.viewer_stack_position, labels.number(index + 1), labels.number(photos.size))
    val label = listOfNotNull(position, stringResource(R.string.viewer_stack_key).takeIf { isKeyPhoto }).joinToString()
    val blurred = remember(photos, index) { photos.thumbhash(index)?.let(::placeholder)?.asImageBitmap() }
    val shown = remember(image, blurred) { image?.asImageBitmap() ?: blurred }
    Box(
        Modifier
            .size(THUMBNAIL)
            .selectable(isShown, role = Role.RadioButton, onClick = onShow)
            .semantics { contentDescription = label }
            .graphicsLayer { alpha = if (isShown) 1f else 0.7f }
            .clip(shape)
            .background(colours.surfaceContainerHighest)
            .then(if (isShown) Modifier.border(2.dp, colours.primary, shape) else Modifier),
    ) {
        if (shown != null) {
            Image(shown, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        }
        if (isKeyPhoto) {
            Box(
                Modifier
                    .align(Alignment.BottomCenter)
                    .padding(bottom = 5.dp)
                    .size(8.dp)
                    .background(Scrim, CircleShape)
                    .padding(1.dp)
                    .background(OnScrim, CircleShape),
            )
        }
    }
}
