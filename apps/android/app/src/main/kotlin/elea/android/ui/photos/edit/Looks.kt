package elea.android.ui.photos.edit

import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Rect
import androidx.compose.foundation.MutatorMutex
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.core.graphics.createBitmap
import androidx.core.graphics.scale
import elea.android.ui.photos.WHOLE
import elea.android.ui.photos.decode
import elea.android.ui.photos.decoding
import elea.core.ApiException
import elea.core.PhotoEdit
import elea.core.Retouch
import elea.engine.Exposing
import elea.engine.Fitting
import elea.engine.LookTable
import elea.engine.Offer
import elea.engine.Offers
import elea.engine.Pixels
import elea.engine.Sitting
import elea.engine.Subject
import elea.store.Library
import elea.store.Rendition
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.asExecutor
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/** Enough of a photo to cut a tile from, also when little of it is left, and to fit looks by it. */
private const val SMALL_SIDE = 768

/** How long looks wait for the thumbnail of a slow server before they are fitted by the photo itself. */
private const val PATIENCE = 3_000L

/** What of the library [Looks] of a photo need. */
internal interface LookStore {
    /** The presets in the JSON of the server, and again whenever they changed. */
    val presets: Flow<String>

    /** Asks the server for the presets, if it can be asked. */
    suspend fun refresh()

    /** Null when it cannot be had, for now or at all. */
    suspend fun table(sha256: String): ByteArray?

    /** The one the server has of the photo without its edit; null when it cannot be had. */
    suspend fun thumbnail(): Pixels?
}

internal class LibraryLooks(
    private val library: Library,
    private val key: Long,
) : LookStore {
    override val presets get() = library.presets.all

    override suspend fun refresh() {
        unlessRefused { library.presets.refresh() }
    }

    override suspend fun table(sha256: String) = unlessRefused { library.presets.table(sha256) }

    override suspend fun thumbnail(): Pixels? {
        val file =
            library.unedited(key, Rendition.THUMBNAIL, fetch = false)
                ?: withTimeoutOrNull(PATIENCE) { unlessRefused { library.unedited(key, Rendition.THUMBNAIL) } }
        val picture = file?.let { decode(it, WHOLE) } ?: return null
        return withContext(decoding) { picture.toPixels() }
    }
}

/** What [ask] gets from the server; null when it cannot be asked, which the timeline tells. */
internal suspend fun <T> unlessRefused(ask: suspend () -> T): T? =
    try {
        ask()
    } catch (_: ApiException) {
        null
    }

/** All of this picture in sRGB, with no side longer than [longest]. */
internal fun Bitmap.toPixels(longest: Int = SMALL_SIDE): Pixels {
    val scale = min(1f, longest / max(width, height).toFloat())
    val (across, down) = listOf(width, height).map { max((it * scale).roundToInt(), 1) }
    val small = createBitmap(across, down, colorSpace = SRGB)
    // Halved until it is close, for the filter looks at no more than four pixels.
    var picture = drawable()
    while (picture.width >= across * 2 && picture.height >= down * 2) {
        picture = picture.scale(picture.width / 2, picture.height / 2)
    }
    Canvas(small).drawBitmap(picture, null, Rect(0, 0, across, down), smooth)
    return Pixels(across, down, ByteArray(small.byteCount).also { small.copyPixelsToBuffer(ByteBuffer.wrap(it)) })
}

/**
 * What looks are laid on: light and colour of a photo without one, its retouching, how it is turned and cropped, and
 * how an exposure changes its light.
 */
private data class Ground(
    val own: String,
    val edit: PhotoEdit,
    val retouch: Retouch,
    val exposing: Exposing,
)

/** What a look becomes on the photo, and the photo in it; neither when it cannot be had. */
internal class Fitted(
    val style: Fitting?,
    val tile: Pixels?,
    /** Which [Ground] and presets it is for. */
    val round: Int,
)

/** What can be laid on the photo that is edited, fitted to it. Everything is worked out on the [desk], one at a time. */
@Stable
internal class Looks(
    private val state: EditorState,
    private val store: LookStore,
    /** Pixels along each side of a tile. */
    private val side: Int,
    private val desk: CoroutineDispatcher = Dispatchers.Default.limitedParallelism(1),
    /** The photo without its edit, small. */
    private val photo: () -> Pixels,
) : AutoCloseable {
    private var listed: Offers? by mutableStateOf(null)
    private var list: String? = null
    private var subject: Subject? = null
    private var sitting: Sitting? = null
    private var isClosed = false

    private var ground: Ground? by mutableStateOf(null)
    private val fitted = mutableStateMapOf<String, Fitted>()
    private val choices = MutatorMutex()

    /** Counts what looks were fitted to, so that a tile knows when it has to be made anew; 0 before the first. */
    var round by mutableStateOf(0)
        private set

    /** The correction, the built-in looks and the presets; empty while they are read. */
    var offers: List<Offer> by mutableStateOf(emptyList())
        private set

    /** How many presets only a later app knows. */
    var later by mutableStateOf(0)
        private set

    /** The photo without any look. */
    var plain: Pixels? by mutableStateOf(null)
        private set

    /** The id of the one that is laid on the photo as soon as it is fitted. */
    var awaited: String? by mutableStateOf(null)
        private set

    /** The one the photo has; null for none, and for one there is no more. */
    val chosen: Offer? by derivedStateOf {
        val id = listed?.idIn(state.colour)
        offers.find { it.id == id }
    }

    private val wanted
        get() =
            state.run {
                val exposing = colour.withoutStyle().exposing(masks, editing)
                Ground(colour.startingFrom(base).own, draft.edit, now.retouch, exposing)
            }

    /** The last there is of an [offer], also while it is fitted anew. */
    fun fittedOf(offer: Offer): Fitted? = fitted[offer.id]

    /** Keeps up with the presets and the photo until it is cancelled. */
    suspend fun follow(): Unit =
        coroutineScope {
            launch { store.refresh() }
            combine(store.presets, snapshotFlow { wanted }, ::Pair).collectLatest { (list, ground) ->
                withContext(desk) { read(list) }
                val thumbnail = if (subject == null) store.thumbnail() else null
                withContext(desk) { seat(ground, thumbnail) }
            }
        }

    private fun read(next: String) {
        if (isClosed || next == list) return
        val old = listed
        val read = Offers(next)
        list = next
        listed = read
        offers = read.all
        later = read.later
        old?.close()
        // Fitted anew, though to the same ground: a preset may be another one.
        ground = null
    }

    private fun seat(
        next: Ground,
        thumbnail: Pixels?,
    ) {
        if (isClosed || next == ground) return
        val about =
            subject ?: photo().let { Subject(it, thumbnail ?: it) }.also { subject = it }
        sitting?.close()
        val seated =
            state.draft.size.run {
                val edit = EDITS.encodeToString(next.edit)
                Sitting(about, next.own, edit, width, height, side, next.exposing, next.retouch)
            }
        sitting = seated
        plain = seated.tile(null, null)
        ground = next
        round += 1
    }

    /** Fits an [offer] to the photo, unless it is; null when that cannot be. */
    suspend fun fit(offer: Offer): Fitting? {
        fitted[offer.id]?.takeIf { it.round == round && it.style != null }?.let { return it.style }
        val bytes = offer.table?.let { store.table(it) }
        return withContext(desk) {
            val (offers, sitting) = (listed ?: return@withContext null) to (sitting ?: return@withContext null)
            val done = fitted[offer.id]?.takeIf { it.round == round && it.style != null }
            if (isClosed || done != null) return@withContext done?.style
            val table = offer.table?.let { sha256 -> bytes?.let { LookTable.of(sha256, it) } }
            table.use {
                val style = sitting.fitting(offers, offer.id, table)
                fitted[offer.id] = Fitted(style, style?.let { sitting.tile(it, table) }, round)
                style
            }
        }
    }

    /** Lays an [offer] on the photo once it is fitted, unless another is chosen before that; none for null. */
    suspend fun lay(
        offer: Offer?,
        strength: Double = 100.0,
    ): Unit =
        choices.mutate {
            if (offer == null) {
                state.change(state.colour.withoutStyle())
                return@mutate
            }
            awaited = offer.id
            try {
                var style: Fitting?
                do {
                    snapshotFlow { ground == wanted }.first { it }
                    style = fit(offer)
                    // Something may have been undone meanwhile.
                } while (ground != wanted)
                style?.let { state.change(state.colour.with(it, strength)) }
            } finally {
                awaited = null
            }
        }

    /** Whatever is being worked out ends first. */
    override fun close() =
        desk.asExecutor().execute {
            isClosed = true
            sitting?.close()
            subject?.close()
            listed?.close()
        }
}
