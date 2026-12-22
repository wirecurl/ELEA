package elea.android.ui.photos

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import elea.store.Cover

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
