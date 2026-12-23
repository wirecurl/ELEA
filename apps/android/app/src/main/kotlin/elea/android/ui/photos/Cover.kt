package elea.android.ui.photos

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import elea.store.Cover
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel

/** Loads the images of [covers] at least [pixels] wide and high, the first ones first. */
internal fun ImageLoader<Bitmap>.wantCovers(
    covers: List<Cover>,
    pixels: Int,
) = want(
    Wanted(LongArray(covers.size) { covers[it].key }, IntArray(covers.size) { covers[it].version }, pixels),
    fetch = true,
)

/** A cover as far as it has come: the image, else its blurred placeholder. */
@Composable
internal fun CoverImage(
    cover: Cover,
    images: ImageLoader<Bitmap>,
    modifier: Modifier = Modifier,
) {
    val blurred = remember(cover) { cover.thumbhash?.let(::placeholder)?.asImageBitmap() }
    val image = images.arrivals.let { _ -> images[cover.key] }
    val shown = remember(image, blurred) { image?.asImageBitmap() ?: blurred }
    Box(modifier.background(MaterialTheme.colorScheme.surfaceContainerHighest)) {
        if (shown != null) Image(shown, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
    }
}

/** Images for covers that outlast a rotation. */
private class Covers(
    context: Context,
    library: Library,
) : RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    val images = thumbnails(context, library, work, most = 64L shl 20)

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

@Composable
internal fun rememberCovers(library: Library): ImageLoader<Bitmap> {
    val context = LocalContext.current.applicationContext
    return retain(library) { Covers(context, library) }.images
}
