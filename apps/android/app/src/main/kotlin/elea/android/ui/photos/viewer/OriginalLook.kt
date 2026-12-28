package elea.android.ui.photos.viewer

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import androidx.compose.foundation.interaction.MutableInteractionSource
import androidx.compose.foundation.interaction.PressInteraction
import androidx.compose.foundation.layout.size
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ElevatedFilterChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.retain.retain
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalViewConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.originalOf
import elea.core.ApiException
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.store.Asset
import elea.store.EditState
import elea.store.Library
import elea.store.Rendition
import elea.store.Resource
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** What there is to say of the original of a photo while somebody wants to see it. */
internal enum class OriginalNote {
    /** The photo shows as it was taken. */
    SAME,
    LOADING,
    SHOWN,
    FAILED,
}

/** Shows a photo as it was taken in place of what was made of it: while a finger holds it, or from one tap to the next. */
@Stable
internal class OriginalLook(
    /** What is in the picture that otherwise shows. */
    private val edit: PhotoEdit = PhotoEdit.NONE,
) : Holdable {
    /** Whether the photo shows other than as it was taken. */
    var exists by mutableStateOf(false)

    /** Whether the original is wanted now. What shows stays until it is there. */
    var isOn by mutableStateOf(false)
        private set
    private var isHeld = false
    private var saysSame by mutableStateOf(false)
    private var hasFailed by mutableStateOf(false)
    private var preview: ImageBitmap? by mutableStateOf(null)
    private var full: ImageBitmap? by mutableStateOf(null)

    /** Grows when somebody wants to see one again that could not be loaded. */
    var tries by mutableIntStateOf(0)
        private set

    /** What to draw instead of the photo. */
    val shown: ImageBitmap? get() = if (isOn) full ?: preview else null

    /** What [shown] is of, measured by the preview, which has the shape of the original. */
    val original: Original? get() =
        if (shown ==
            null
        ) {
            null
        } else {
            preview?.let { Original(PhotoSize(it.width, it.height), edit) }
        }

    val note: OriginalNote?
        get() =
            when {
                saysSame -> OriginalNote.SAME
                !isOn -> null
                shown != null -> OriginalNote.SHOWN
                hasFailed -> OriginalNote.FAILED
                else -> OriginalNote.LOADING
            }

    /** Whether a photo so many pixels [wide] on the screen shows more than the preview of the original has. */
    fun lacksDetail(wide: Float): Boolean = isOn && full == null && preview.let { it != null && wide > it.width }

    override fun hold() {
        // One that is there to stay is no reason to hold it.
        if (isOn && !hasFailed) return
        isHeld = true
        show()
    }

    override fun letGo() {
        if (isHeld) hide()
    }

    fun toggle() = if (isOn) hide() else show()

    private fun show() {
        saysSame = !exists
        if (!exists) return
        if (hasFailed) tries += 1
        hasFailed = false
        isOn = true
    }

    private fun hide() {
        isHeld = false
        // What cannot be shown is there to be read, however short the press was.
        if (note != OriginalNote.FAILED) isOn = false
    }

    /** Shows the photo again, since something is done to it. */
    fun end() {
        isHeld = false
        isOn = false
    }

    /** Takes back what was said in place of a picture. */
    fun quiet() {
        saysSame = false
        if (note == OriginalNote.FAILED) isOn = false
    }

    /** Takes the preview of the original, or null if there is none to show. */
    fun take(picture: ImageBitmap?) {
        preview = picture
        hasFailed = picture == null
    }

    /** Takes the original in full. */
    fun takeFull(picture: ImageBitmap?) {
        full = picture
    }
}

/** How long a photo is looked at before its original is loaded, so that none is for those swiped past. */
private val LOOK = 250.milliseconds

/** How long is said that there is no other picture. */
private val NOTE = 3.seconds

/**
 * The look at the original of the [asset], which is loaded ahead; null for a video and what only the phone knows. It ends
 * when the photo is worked on or [live] plays, and ends that itself.
 */
@Composable
internal fun rememberOriginalLook(
    library: Library,
    asset: Asset?,
    state: ViewerState,
    live: LivePhoto?,
): OriginalLook? {
    if (asset == null || asset.isVideo) return null
    val context = LocalContext.current.applicationContext
    val phone = remember(context, library) { PhoneImages(context, library.phone) }
    val original = asset.original
    // The edit in the picture that shows; that of a drawing still to come is not in the one before.
    val edit = asset.edit?.takeIf { asset.isRedrawn || it.state == EditState.READY }?.settings ?: PhotoEdit.NONE
    // Another edit is there to be seen itself; that the server has drawn this one changes nothing.
    val look = retain(asset.key, original?.id, asset.edit?.settings, edit) { OriginalLook(edit) }
    SideEffect { look.exists = original != null }
    LaunchedEffect(look, state.isOpen, look.tries) {
        if (original == null || !state.isOpen || look.shown != null) return@LaunchedEffect
        delay(LOOK)
        look.take(unlessRefused { originalOf(library, phone, asset.key) })
    }
    val wantsDetail by remember(look, state) { derivedStateOf { look.lacksDetail(state.width) } }
    LaunchedEffect(look, wantsDetail) {
        if (wantsDetail &&
            original != null
        ) {
            look.takeFull(unlessRefused { fullOf(library, phone, asset, original) })
        }
    }
    val yields = live?.plays == true || state.framing != null || state.editing
    LaunchedEffect(look, yields) { if (yields) look.end() }
    LaunchedEffect(look, look.isOn) { if (look.isOn) live?.stop() }
    val note = look.note
    LaunchedEffect(look, note) {
        if (note != OriginalNote.SAME && note != OriginalNote.FAILED) return@LaunchedEffect
        delay(NOTE)
        look.quiet()
    }
    return look
}

private suspend fun fullOf(
    library: Library,
    phone: PhoneImages,
    asset: Asset,
    original: Resource,
): Bitmap? {
    val key = asset.key
    phone.original(key, MOST_BYTES)?.let { return it }
    val type = original.mimeType
    val isReadable = !original.isRaw && type != null && ImageDecoder.isMimeTypeSupported(type)
    if (isReadable) library.original(key, Rendition.ORIGINAL)?.let { wholeOf(it) }?.let { return it }
    // The server makes one only of the file of the photo.
    return if (original.id == asset.file.id) library.fullSize(key)?.let { wholeOf(it) } else null
}

private inline fun unlessRefused(load: () -> Bitmap?): ImageBitmap? =
    try {
        load()?.asImageBitmap()
    } catch (_: ApiException) {
        null
    }

/** Says that the photo is edited. A tap switches to its original and back, holding shows it for as long. */
@Composable
internal fun EditedChip(look: OriginalLook) {
    val presses = remember { MutableInteractionSource() }
    val haptics = LocalHapticFeedback.current
    val patience = LocalViewConfiguration.current.longPressTimeoutMillis
    var wasHeld by remember { mutableStateOf(false) }
    LaunchedEffect(look, presses) {
        var waiting: Job? = null
        presses.interactions.collect {
            when (it) {
                is PressInteraction.Press -> {
                    wasHeld = false
                    waiting =
                        launch {
                            delay(patience)
                            // One that is there to stay is no reason to hold it.
                            if (look.isOn) return@launch
                            wasHeld = true
                            haptics.performHapticFeedback(HapticFeedbackType.LongPress)
                            look.hold()
                        }
                }

                is PressInteraction.Release, is PressInteraction.Cancel -> {
                    waiting?.cancel()
                    look.letGo()
                }
            }
        }
    }
    val isLoading = look.note == OriginalNote.LOADING
    val label = stringResource(if (look.isOn) R.string.viewer_original_hide else R.string.viewer_original_show)
    ElevatedFilterChip(
        selected = look.isOn,
        // The end of holding it is a click as well.
        onClick = { if (wasHeld) wasHeld = false else look.toggle() },
        label = { Text(stringResource(if (look.isOn) R.string.viewer_original else R.string.viewer_edited)) },
        modifier =
            Modifier.semantics {
                onClick(label) {
                    look.toggle()
                    true
                }
            },
        leadingIcon =
            if (isLoading) {
                { CircularProgressIndicator(Modifier.size(18.dp), strokeWidth = 2.dp) }
            } else {
                null
            },
        interactionSource = presses,
    )
}
