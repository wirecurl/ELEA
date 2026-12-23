package elea.android.ui.people

import android.graphics.Bitmap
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
import androidx.compose.ui.res.painterResource
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.ImageSource
import elea.android.ui.photos.Wanted
import elea.android.ui.photos.decode
import elea.core.ApiException
import elea.store.Face
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel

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

private class FaceSource(
    private val library: Library,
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
            library.faceImage(key, fetch)?.let { decode(it, pixels) }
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
    val faces = retain(library) { FaceImages(FaceSource(library)) }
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
