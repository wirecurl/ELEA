package elea.android.ui.photos.versions

import android.graphics.Bitmap
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import elea.android.R
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.WHOLE
import elea.android.ui.photos.decode
import elea.android.ui.photos.edit.pixels
import elea.android.ui.photos.originalOf
import elea.android.ui.photos.versions.ShownState.Place
import elea.android.ui.photos.viewer.OtherEdit
import elea.core.ApiException
import elea.core.PhotoEdit
import elea.core.PhotoSize
import elea.core.photoSizeOf
import elea.store.Asset
import elea.store.EditState
import elea.store.Library
import elea.store.PhotoState
import kotlinx.coroutines.delay
import kotlin.math.roundToInt
import kotlin.time.Duration.Companion.milliseconds

/** What there is to say of the state that somebody looks at while the photo does not show as it. */
internal enum class VersionNote(
    @StringRes val text: Int,
) {
    LOADING(R.string.versions_loading),
    FAILED(R.string.versions_unshowable),

    /** It has settings only a later app knows. */
    UNKNOWN(R.string.versions_unknown),
}

/**
 * The look at one after the other of the states a photo can show, which changes nothing of what it does show. It holds at
 * most one picture.
 */
@Stable
internal class VersionLook {
    private var place: Place? by mutableStateOf(null)
    private var shown: PhotoState? = null

    /** What is drawn in place of the photo, and of which state that is. What shows stays until the next one is there. */
    private var drawn: Pair<PhotoState, ImageBitmap>? by mutableStateOf(null)
    val picture: ImageBitmap? get() = drawn?.second

    var note: VersionNote? by mutableStateOf(null)
        private set

    /** Whether a picture is there or being drawn, which takes the memory that all pixels of the photo would. */
    val takesRoom: Boolean get() = picture != null || note == VersionNote.LOADING

    fun pick(state: ShownState) {
        place = state.place
    }

    /** Goes back to what the photo shows once that is another of the [states]: after an edit its outcome is looked at. */
    fun keepUp(states: List<ShownState>) {
        val now = states.first { it.isShown }.state
        val before = shown
        shown = now
        if (before != null && before != now && !isAlike(before.text, now.text)) place = null
    }

    /** The one looked at among these [states]: what the photo shows, unless another was picked that is still there. */
    fun pickedOf(states: List<ShownState>): ShownState =
        states.firstOrNull { it.place == place } ?: states.first { it.isShown }

    /** Stays with a version that gets another name. */
    fun follow(
        from: String,
        to: String,
    ) {
        if (place == Place.Named(from)) place = Place.Named(to)
    }

    /** Has a [picked] state in place of the photo, which [draw] makes a picture of if it can. */
    suspend fun show(
        picked: ShownState,
        draw: suspend (ShownState) -> ImageBitmap?,
    ) {
        note = null
        if (drawn?.first == picked.state) return
        if (picked.isShown || !picked.isKnown) {
            drawn = null
            if (!picked.isKnown && !picked.isShown) note = VersionNote.UNKNOWN
            return
        }
        note = VersionNote.LOADING
        val picture = draw(picked)
        drawn = picture?.let { picked.state to it }
        note = if (picture == null) VersionNote.FAILED else null
    }

    /** What of the photo [picture] shows where the photo has an [edit] in the picture that otherwise shows. */
    fun comparison(
        file: PhotoSize?,
        edit: PhotoEdit,
    ): OtherEdit? =
        drawn?.let { (state, picture) ->
            val size = uncropped(PhotoSize(picture.width, picture.height), state.edit)
            OtherEdit(photoSizeOf(file, size), edit, state.edit)
        }

    fun end() {
        place = null
        drawn = null
        note = null
    }
}

/** The size of what an [edit] made this [picture] of, as near as its pixels tell. */
private fun uncropped(
    picture: PhotoSize,
    edit: PhotoEdit,
): PhotoSize =
    PhotoSize((picture.width / edit.crop.width).roundToInt(), (picture.height / edit.crop.height).roundToInt())
        .turned(edit.quarterTurns)

/** How long a state is looked at before it is drawn, so that none is for those the finger only went over. */
private val LOOK = 80.milliseconds

/** Draws for the [look] at the [states] of the [asset] while [isOpen], and lets go of what it holds after that. */
@Composable
internal fun DrawsVersions(
    look: VersionLook,
    library: Library,
    asset: Asset,
    states: List<ShownState>,
    isOpen: Boolean,
) {
    val context = LocalContext.current.applicationContext
    val phone = remember(context, library) { PhoneImages(context, library.phone) }
    LaunchedEffect(look, states) { look.keepUp(states) }
    val picked = look.pickedOf(states)
    LaunchedEffect(look, isOpen, picked.state, picked.isShown) {
        if (!isOpen) return@LaunchedEffect look.end()
        look.show(picked) {
            delay(LOOK)
            pictureOf(library, phone, asset.key, it)?.asImageBitmap()
        }
    }
}

private suspend fun pictureOf(
    library: Library,
    phone: PhoneImages,
    key: Long,
    state: ShownState,
): Bitmap? =
    try {
        if (state.place == Place.Original) {
            originalOf(library, phone, key)
        } else {
            library.drawnAs(key, state.state)?.let { decode(it, WHOLE) }
        }
    } catch (_: ApiException) {
        null
    }

/** The edit in the picture that shows of this; that of a drawing still to come is not in the one before. */
internal val Asset.shownEdit: PhotoEdit
    get() = edit?.takeIf { isRedrawn || it.state == EditState.READY }?.settings ?: PhotoEdit.NONE

internal val Asset.fileSize: PhotoSize? get() = file.pixels
