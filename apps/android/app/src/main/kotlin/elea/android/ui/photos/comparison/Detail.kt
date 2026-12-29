package elea.android.ui.photos.comparison

import android.graphics.Bitmap
import android.graphics.Paint
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.graphics.drawscope.drawIntoCanvas
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.platform.LocalContext
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import elea.android.ui.photos.edit.CloseUp
import elea.android.ui.photos.edit.DETAIL_STAYS
import elea.android.ui.photos.edit.FINGERS_REST
import elea.android.ui.photos.edit.OnLittleMemory
import elea.android.ui.photos.viewer.Frame
import elea.android.ui.photos.viewer.FullSize
import elea.android.ui.photos.viewer.Zoom
import elea.core.ApiException
import elea.core.PhotoSize
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Deferred
import kotlinx.coroutines.async
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest

/** What a pane shows of a photo in more pixels than its preview has, and what there is to say while it cannot. */
internal data class Detail(
    val closeUp: CloseUp? = null,
    val note: FullSize.Note? = null,
)

/** The memory for all the photos on the screen, and the most for one: enough for what a large screen shows of it. */
private const val SHARE = 64
private const val MOST = 128L shl 20
private const val MOST_EACH = 32L shl 20

/** How many pixels each of so [many] photos on the screen may have of its file, on a phone with so much [memory]. */
internal fun pixelsEach(
    memory: Long,
    many: Int,
): Int = (minOf(minOf(memory / SHARE, MOST) / many.coerceAtLeast(1), MOST_EACH) / 4).toInt()

/** What a pane asks for: the photo in its [frame] as [zoom] shows it, in at most so many pixels. */
private data class Wanted(
    val frame: Frame,
    val zoom: Zoom,
    val most: Int,
    /** A server that was out of reach is asked again once it is not. */
    val online: Boolean,
)

/**
 * Reads what the pane of the photo with this [key] shows of it, once that is more than its [preview] has and the fingers
 * rest. It lets go of that when the photo is small again or the system needs the memory.
 */
@Composable
internal fun rememberDetail(
    library: Library,
    key: Long,
    version: Int,
    preview: Bitmap?,
    frame: Frame,
    stage: StageState,
    most: Int,
    online: Boolean,
): State<Detail> {
    val context = LocalContext.current.applicationContext
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    val detail = remember(library, key, version) { mutableStateOf(Detail()) }
    val wanted = rememberUpdatedState { Wanted(frame, stage.zoom, most, online) }
    DisposableEffect(context, detail) {
        val callbacks = OnLittleMemory { detail.value = Detail() }
        context.registerComponentCallbacks(callbacks)
        onDispose { context.unregisterComponentCallbacks(callbacks) }
    }
    if (preview != null) {
        LaunchedEffect(context, library, key, detail, preview, lifecycle) {
            // Back from other apps, it is read again if the system wanted the memory meanwhile.
            lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
                follow(
                    { wanted.value().takeIf { it.frame.outgrows(it.zoom, preview.width) } },
                    preview.width,
                    open = { ShownFile.open(context, library, key, preview, it) },
                    last = { detail.value.closeUp },
                ) { detail.value = it }
            }
        }
    }
    return detail
}

private suspend fun follow(
    wanted: () -> Wanted?,
    wide: Int,
    open: suspend (most: Int) -> ShownFile?,
    last: () -> CloseUp?,
    show: (Detail) -> Unit,
) = coroutineScope {
    val file = OpenedOnce(this, open)
    try {
        snapshotFlow(wanted).collectLatest { now ->
            if (now == null) {
                delay(DETAIL_STAYS)
                show(Detail())
                return@collectLatest
            }
            delay(FINGERS_REST)
            if (!file.isThere) show(Detail(last(), FullSize.Note.LOADING))
            show(
                try {
                    Detail(file.get(now.most)?.read(last(), now.most) { now.frame.cutOf(now.zoom, it, wide) })
                } catch (e: ApiException) {
                    val isOffline = e is ApiException.Unreachable
                    Detail(note = if (isOffline) FullSize.Note.OFFLINE else FullSize.Note.FAILED)
                },
            )
        }
    } finally {
        file.close()
    }
}

/** The file of a photo, which goes on being fetched while the fingers move, and is asked for again after a failure. */
private class OpenedOnce(
    private val scope: CoroutineScope,
    private val open: suspend (most: Int) -> ShownFile?,
) : AutoCloseable {
    private var opening: Deferred<Result<ShownFile?>>? = null
    private var opened: ShownFile? = null

    var isThere = false
        private set

    suspend fun get(most: Int): ShownFile? {
        if (isThere) return opened
        val running =
            opening ?: scope
                .async {
                    try {
                        Result.success(open(most).also { opened = it })
                    } catch (e: ApiException) {
                        Result.failure(e)
                    }
                }.also { opening = it }
        val result = running.await()
        opening = null
        opened = result.getOrThrow()
        isThere = true
        return opened
    }

    override fun close() {
        opened?.close()
    }
}

private val smooth = Paint(Paint.FILTER_BITMAP_FLAG)

/** Draws what [closeUp] gives over the photo at [place]; both are read while drawing. */
internal fun Modifier.drawCloseUp(
    place: () -> Rect,
    closeUp: () -> CloseUp?,
): Modifier =
    drawBehind {
        val (bitmap, lie) = closeUp()?.run { bitmap to lie } ?: return@drawBehind
        val rect = place()
        val matrix =
            lie.matrix(PhotoSize(1, 1)).apply {
                postScale(rect.width, rect.height)
                postTranslate(rect.left, rect.top)
            }
        drawIntoCanvas { it.nativeCanvas.drawBitmap(bitmap, matrix, smooth) }
    }
