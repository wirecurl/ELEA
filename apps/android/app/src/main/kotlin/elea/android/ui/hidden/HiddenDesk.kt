package elea.android.ui.hidden

import android.content.Context
import android.content.res.Resources
import android.graphics.Bitmap
import androidx.annotation.DrawableRes
import androidx.annotation.PluralsRes
import androidx.annotation.StringRes
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.setValue
import elea.android.R
import elea.android.ui.household.text
import elea.android.ui.photos.ImageLoader
import elea.android.ui.photos.ImageSource
import elea.android.ui.photos.Labels
import elea.android.ui.photos.WHOLE
import elea.android.ui.photos.bitmaps
import elea.android.ui.photos.decode
import elea.android.ui.photos.viewer.VideoSource
import elea.core.ApiException
import elea.store.HiddenArea
import elea.store.HiddenPhoto
import elea.store.PhoneFile
import elea.store.VideoCodec
import elea.store.VideoExtent
import elea.store.VideoFile
import elea.store.timeline
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import okhttp3.Call

/** What can be done with something that is hidden. */
internal enum class HiddenAction(
    @DrawableRes val icon: Int,
    @StringRes val label: Int,
    @PluralsRes val done: Int,
) {
    UNHIDE(R.drawable.lucide_eye, R.string.hidden_unhide, R.plurals.hidden_unhidden),
    TRASH(R.drawable.lucide_trash, R.string.action_trash, R.plurals.hidden_trashed),
    RESTORE(R.drawable.lucide_rotate_ccw, R.string.action_restore, R.plurals.hidden_restored),
    DELETE(R.drawable.lucide_trash, R.string.hidden_delete, R.plurals.hidden_deleted),
}

/** What can be done with [photos], of which only those that are not in the trash yet can go there. */
internal fun actionsFor(photos: List<HiddenPhoto>): List<HiddenAction> =
    if (photos.any { it.expiry == null }) {
        listOf(HiddenAction.UNHIDE, HiddenAction.TRASH)
    } else {
        listOf(HiddenAction.UNHIDE, HiddenAction.RESTORE, HiddenAction.DELETE)
    }

/** Those of [photos] that [action] changes. */
internal fun changedBy(
    action: HiddenAction,
    photos: List<HiddenPhoto>,
): List<HiddenPhoto> = if (action == HiddenAction.TRASH) photos.filter { it.expiry == null } else photos

/** The photos in the order the server has them, and the timeline that shows them. */
internal class HiddenShelf(
    val photos: List<HiddenPhoto>,
) {
    val timeline = photos.timeline()
    private val byKey = photos.associateBy { it.key }

    operator fun get(key: Long): HiddenPhoto? = byKey[key]
}

internal sealed interface HiddenOutcome {
    class Done(
        val action: HiddenAction,
        val count: Int,
    ) : HiddenOutcome

    class Failed(
        val failure: ApiException,
    ) : HiddenOutcome
}

internal fun HiddenOutcome.text(
    resources: Resources,
    labels: Labels,
): String =
    when (this) {
        is HiddenOutcome.Done -> labels.count(action.done, count)
        is HiddenOutcome.Failed -> failure.text(resources)
    }

/** What is open: its pictures, in memory alone and only for as long as it is open, and what the user does with it. */
@Stable
internal class HiddenDesk(
    context: Context,
    val area: HiddenArea,
) : RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    /** Null before the server told. */
    var shelf: HiddenShelf? by mutableStateOf(null)
        private set
    val images: ImageLoader<Bitmap> = bitmaps(context, Thumbnails(), work)

    /** Something is on its way to the server. */
    var isBusy by mutableStateOf(false)
        private set

    private val told = Channel<HiddenOutcome>(Channel.CONFLATED)
    val outcomes = told.receiveAsFlow()

    fun show(photos: List<HiddenPhoto>?) {
        if (photos != null && photos !== shelf?.photos) shelf = HiddenShelf(photos)
    }

    fun act(
        action: HiddenAction,
        photos: List<HiddenPhoto>,
    ) {
        if (isBusy || photos.isEmpty()) return
        isBusy = true
        val ids = photos.map { it.id }
        work.launch {
            try {
                when (action) {
                    HiddenAction.UNHIDE -> area.unhide(ids)
                    HiddenAction.TRASH -> area.trash(ids)
                    HiddenAction.RESTORE -> area.restore(ids)
                    HiddenAction.DELETE -> area.delete(ids)
                }
                told.trySend(HiddenOutcome.Done(action, ids.size))
            } catch (e: ApiException) {
                told.trySend(HiddenOutcome.Failed(e))
            } finally {
                isBusy = false
            }
        }
    }

    /** Lets the server know that somebody is there. */
    fun keepOpen() {
        work.launch {
            try {
                area.keepOpen()
            } catch (_: ApiException) {
                // The area notices by itself when the server has closed it.
            }
        }
    }

    /** The large picture the server made; null when it cannot be had. */
    suspend fun preview(photo: HiddenPhoto): Bitmap? =
        try {
            area.preview(photo.id)?.let { decode(it, WHOLE) }
        } catch (_: ApiException) {
            null
        }

    private inner class Thumbnails : ImageSource<Bitmap> {
        /** Nothing of it is kept on the phone. */
        override suspend fun find(
            key: Long,
            pixels: Int,
        ): Bitmap? = null

        override suspend fun fetch(
            key: Long,
            pixels: Int,
        ): Bitmap? {
            val photo = shelf?.get(key) ?: return null
            return try {
                area.thumbnail(photo.id)?.let { decode(it, pixels) }
            } catch (_: ApiException) {
                null
            }
        }
    }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

/** The video of the hidden photo or video with this [id], which is never read from the phone's gallery. */
internal data class HiddenVideo(
    private val area: HiddenArea,
    private val id: String,
) : VideoSource {
    override val calls: Call.Factory get() = area.calls

    // The server gives no more than the part that shows.
    override val extents: Flow<VideoExtent> get() = flowOf(VideoExtent())

    override suspend fun own(): PhoneFile? = null

    override suspend fun served(
        codecs: Set<VideoCodec>,
        original: Boolean,
        extent: VideoExtent,
    ) = area.video(id, codecs, original)

    override suspend fun standsInForOriginal(video: VideoFile) = false
}
