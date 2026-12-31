package elea.android.ui.photos.edit

import androidx.annotation.StringRes
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.Offset
import elea.android.R
import elea.android.ui.photos.decoding
import elea.core.Place
import elea.core.TintRange
import elea.engine.Balance
import elea.engine.Base
import elea.engine.Chosen
import elea.engine.Picked
import elea.engine.Setting
import elea.engine.Unpicked
import elea.engine.patchAround
import elea.engine.tintOf
import elea.engine.whiteOf
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.withContext

/** Has a tap on the photo pick something in it, once it [is on][isOn], and tells [onPick] what that is. */
@Stable
internal class PhotoPicker<T>(
    private val onPick: (T) -> Unit,
) : StageTool {
    /** One of its own for each tap, which may be where the last one was. */
    private class Tap(
        val place: Place,
    )

    var isOn by mutableStateOf(false)
        private set

    /** Why nothing came of the last tap. */
    var unpicked: Unpicked? by mutableStateOf(null)
        private set
    private var tapped: Tap? by mutableStateOf(null)

    override val takesAll: Boolean get() = false

    fun turn(isOn: Boolean) {
        this.isOn = isOn
        unpicked = null
        tapped = null
    }

    override fun strokeAt(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Stroke? = null

    override fun tap(
        at: Offset,
        map: StageMap,
        reach: MaskReach,
    ): Boolean {
        if (isOn && at in map) tapped = Tap(map.placeAt(at))
        return isOn
    }

    /** Goes by what [find] says of where it is tapped, until it is cancelled. */
    suspend fun follow(find: suspend (Place) -> Picked<T>?) =
        snapshotFlow { tapped }.filterNotNull().collect { tap ->
            val picked = find(tap.place)
            // It was turned off meanwhile, or tapped elsewhere.
            if (tap !== tapped) return@collect
            when (picked) {
                is Chosen -> {
                    onPick(picked.what)
                    turn(false)
                }

                is Unpicked -> {
                    unpicked = picked
                }

                null -> {}
            }
        }
}

internal fun EditorState.balance(white: Balance) =
    change(colour.with(Setting.TEMPERATURE, white.temperature).with(Setting.TINT, white.tint))

/** What makes grey what is at a [place] of this photo, for an edit that starts from this [base]; null beside it. */
internal suspend fun Negative.whiteAt(
    place: Place,
    base: Base,
): Picked<Balance>? =
    withContext(decoding) {
        patchAround(place, own.width, own.height)?.let { whiteOf(own.pixels(it), it, own.space, base) }
    }

/** The colours around that of what is at a [place] of this photo; null beside it. */
internal suspend fun Negative.tintAt(place: Place): Picked<TintRange>? =
    withContext(decoding) {
        patchAround(place, own.width, own.height)?.let { tintOf(own.pixels(it), it, own.space) }
    }

internal val Unpicked.text: Int
    @StringRes
    get() =
        when (this) {
            Unpicked.TOO_BRIGHT -> R.string.edit_white_bright
            Unpicked.TOO_DARK -> R.string.edit_white_dark
            Unpicked.TOO_COLOURFUL -> R.string.edit_white_colourful
            Unpicked.TOO_LARGE -> R.string.edit_mask_tint_large
        }
