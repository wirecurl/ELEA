package elea.android.ui.people

import android.graphics.Bitmap
import android.graphics.Matrix
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.ImageSource
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.Wanted
import elea.android.ui.photos.decode
import elea.android.ui.photos.decoding
import elea.android.ui.photos.previewOf
import elea.core.ApiException
import elea.core.Area
import elea.store.Face
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.withContext
import kotlin.math.roundToInt

/** The server cuts faces out this wide and high. */
private const val PIXELS = 256

/** The pictures of the faces in view, as [FaceImage] tells them; they outlast a rotation, but not the sign-in. */
@Stable
internal class FaceImages(
    source: ImageSource<Bitmap>,
    private val work: CoroutineScope = CoroutineScope(SupervisorJob() + Dispatchers.Main),
) : RetainObserver {
    private val images = ImageLoader(work, source, limit = 32L shl 20, Bitmap::getAllocationByteCount)
    private val inView = ArrayList<Face>()

    operator fun get(face: Face): Bitmap? = images.arrivals.let { _ -> images[face.key] }

    fun show(face: Face) {
        inView += face
        want()
    }

    fun leave(face: Face) {
        inView -= face
        want()
    }

    fun retry() = images.retry()

    private fun want() = images.want(wantedOf(inView), fetch = true)

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

/** Each of [faces] in its latest version only: two of one face would take each other's place forever. */
internal fun wantedOf(faces: List<Face>): Wanted {
    val latest = faces.associate { it.key to it.version }
    return Wanted(latest.keys.toLongArray(), latest.values.toIntArray(), PIXELS)
}

/** How much larger a face is cut out than its frame, which ends at the forehead and the chin; as the server does. */
private const val ROOM = 1.7

/** The square to cut a face at this place out of a picture [width] by [height], as large as that allows. */
internal fun Area.square(
    width: Int,
    height: Int,
): IntRect {
    val most = minOf(width, height)
    val side = (maxOf(this.width * width, this.height * height) * ROOM).roundToInt().coerceIn(1, most)
    val left = ((left + this.width / 2) * width - side / 2.0).roundToInt().coerceIn(0, width - side)
    val top = ((top + this.height / 2) * height - side / 2.0).roundToInt().coerceIn(0, height - side)
    return IntRect(IntOffset(left, top), IntSize(side, side))
}

private suspend fun Bitmap.cutOut(place: Area): Bitmap =
    withContext(decoding) {
        val from = place.square(width, height)
        val smaller = (PIXELS.toFloat() / from.width).coerceAtMost(1f)
        val matrix = Matrix().apply { setScale(smaller, smaller) }
        Bitmap.createBitmap(this@cutOut, from.left, from.top, from.width, from.height, matrix, true)
    }

private class FaceSource(
    private val library: Library,
    private val phone: PhoneImages,
) : ImageSource<Bitmap> {
    override suspend fun find(
        key: Long,
        pixels: Int,
    ) = load(key, pixels, fetch = false)

    override suspend fun fetch(
        key: Long,
        pixels: Int,
    ) = load(key, pixels, fetch = true)

    private suspend fun load(
        key: Long,
        pixels: Int,
        fetch: Boolean,
    ): Bitmap? =
        try {
            val here = library.cutOut(key)
            if (here == null) {
                library.faceImage(key, fetch)?.let { decode(it, pixels) }
            } else {
                previewOf(library, phone, here.photo, fetch)?.cutOut(here.place)
            }
        } catch (_: ApiException) {
            // The page says when the server is out of reach; the face keeps its placeholder.
            null
        }
}

/** The pictures of faces, for whoever shows some. */
internal val LocalFaces = staticCompositionLocalOf<FaceImages> { error("only for who is signed in") }

/** Opens the page of the person with an id, for photos wherever they are shown. */
internal val LocalOpenPerson = staticCompositionLocalOf<(String) -> Unit> { error("only for who is signed in") }

@Composable
internal fun rememberFaces(library: Library): FaceImages {
    val context = LocalContext.current.applicationContext
    val faces = retain(library) { FaceImages(FaceSource(library, PhoneImages(context, library.phone))) }
    val status by library.status.collectAsStateWithLifecycle()
    LaunchedEffect(faces, status.problem) { if (status.problem == null) faces.retry() }
    return faces
}

/** A [face] in a circle, or what stands for one that is not there. */
@Composable
internal fun FaceImage(
    face: Face?,
    modifier: Modifier = Modifier,
) {
    val faces = LocalFaces.current
    if (face != null) {
        DisposableEffect(faces, face) {
            faces.show(face)
            onDispose { faces.leave(face) }
        }
    }
    val image = face?.let { faces[it] }
    val shown = remember(image) { image?.asImageBitmap() }
    Box(
        modifier.clip(CircleShape).background(MaterialTheme.colorScheme.surfaceContainerHighest),
        Alignment.Center,
    ) {
        if (shown != null) {
            Image(shown, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        } else {
            Icon(
                painterResource(R.drawable.lucide_user),
                null,
                Modifier.fillMaxSize(0.4f),
                MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
