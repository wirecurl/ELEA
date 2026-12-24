package elea.android.ui.guests

import android.content.Context
import android.graphics.Bitmap
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import elea.android.R
import elea.android.ui.photos.ImageSource
import elea.android.ui.photos.WHOLE
import elea.android.ui.photos.bitmaps
import elea.android.ui.photos.decode
import elea.core.ApiException
import elea.store.GuestFile
import elea.store.GuestFilter
import elea.store.Guests
import elea.store.Library
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.receiveAsFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.sync.Mutex
import kotlinx.coroutines.sync.withLock

internal enum class GuestDecision(
    @DrawableRes val icon: Int,
    @StringRes val label: Int,
    /** Which files it is about. */
    val from: GuestFilter,
) {
    ACCEPT(R.drawable.lucide_check, R.string.guests_accept, GuestFilter.WAITING),
    REFUSE(R.drawable.lucide_ban, R.string.guests_refuse, GuestFilter.WAITING),
    RESTORE(R.drawable.lucide_rotate_ccw, R.string.guests_restore, GuestFilter.REFUSED),
    DELETE(R.drawable.lucide_trash, R.string.guests_delete, GuestFilter.REFUSED),
}

/** What came of a decision. */
internal sealed interface GuestOutcome {
    class Done(
        val decision: GuestDecision,
        val ids: List<String>,
        /** The names of the albums the files were for. */
        val albums: List<String>,
    ) : GuestOutcome

    class Failed(
        val failure: ApiException,
        /** Whether the list was asked for since and shows what the server has. */
        val isKnown: Boolean,
    ) : GuestOutcome
}

/** The files of guests with their pictures, in memory alone, and what the user decides about them. */
@Stable
internal class GuestDesk(
    context: Context,
    val guests: Guests,
) : RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    val images = bitmaps(context, GuestThumbnails(guests), work)

    /** Something is on its way to the server. */
    var busy by mutableStateOf(false)
        private set

    /** The next decision waits for the one before, since both change the same lists. */
    private val turn = Mutex()

    // Who goes through many at a time wants to know of the last one.
    private val told = Channel<GuestOutcome>(Channel.CONFLATED)
    val outcomes: Flow<GuestOutcome> = told.receiveAsFlow()

    /** Makes a [decision] about [files]; of those to accept the ones the server cannot take stay. */
    fun decide(
        decision: GuestDecision,
        files: List<GuestFile>,
    ) {
        if (busy) return
        val sent = if (decision == GuestDecision.ACCEPT) Acceptance(files).ready else files
        val ids = sent.map(GuestFile::id)
        send(decision, ids, GuestOutcome.Done(decision, ids, sent.mapNotNull { it.batch.album }.distinct()))
    }

    /** Lets the files with these [ids], which were refused just now, wait again; that they are back says enough. */
    fun undoRefusal(ids: List<String>) = send(GuestDecision.RESTORE, ids, done = null)

    private fun send(
        decision: GuestDecision,
        ids: List<String>,
        done: GuestOutcome.Done?,
    ) {
        if (ids.isEmpty()) return
        busy = true
        work.launch {
            turn.withLock {
                try {
                    when (decision) {
                        GuestDecision.ACCEPT -> guests.accept(ids)
                        GuestDecision.REFUSE -> guests.refuse(ids)
                        GuestDecision.RESTORE -> guests.restore(ids)
                        GuestDecision.DELETE -> guests.delete(ids)
                    }
                    done?.let { told.trySend(it) }
                } catch (e: ApiException) {
                    told.trySend(GuestOutcome.Failed(e, guests.list(decision.from).value.isCurrent))
                }
                busy = false
            }
        }
    }

    /** The large picture the server made of a file; null when it cannot be had. */
    suspend fun preview(file: GuestFile): Bitmap? =
        try {
            guests.preview(file.id)?.let { decode(it, WHOLE) }
        } catch (_: ApiException) {
            null
        }

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

private class GuestThumbnails(
    private val guests: Guests,
) : ImageSource<Bitmap> {
    /** The phone keeps no file of a stranger. */
    override suspend fun find(
        key: Long,
        pixels: Int,
    ): Bitmap? = null

    override suspend fun fetch(
        key: Long,
        pixels: Int,
    ): Bitmap? {
        val id = GuestFilter.entries.firstNotNullOfOrNull { idOf(key, it) } ?: return null
        return try {
            guests.thumbnail(id)?.let { decode(it, pixels) }
        } catch (_: ApiException) {
            null
        }
    }

    private fun idOf(
        key: Long,
        filter: GuestFilter,
    ): String? =
        guests
            .list(filter)
            .value.files
            ?.firstOrNull { it.key == key }
            ?.id
}

/** To be kept above the pages, so that what was seen stays there without the server. */
@Composable
internal fun rememberGuestDesk(library: Library): GuestDesk {
    val context = LocalContext.current.applicationContext
    return retain(library) { GuestDesk(context, library.guests) }
}
