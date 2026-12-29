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
import elea.engine.Balance
import elea.engine.Setting
import elea.engine.Unpicked
import elea.engine.White
import elea.engine.patchAround
import elea.engine.whiteOf
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.withContext

/** Has a tap on the photo of [state] say what is grey in it, once it [is on][isOn], and sets the white balance so. */
@Stable
internal class WhitePicker(
    private val state: EditorState,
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
    suspend fun follow(find: suspend (Place) -> White?) =
        snapshotFlow { tapped }.filterNotNull().collect { tap ->
            val white = find(tap.place)
            // It was turned off meanwhile, or tapped elsewhere.
            if (tap !== tapped) return@collect
            when (white) {
                is Balance -> {
                    val warm = state.colour.with(Setting.TEMPERATURE, white.temperature)
                    state.change(warm.with(Setting.TINT, white.tint))
                    turn(false)
                }

                is Unpicked -> {
                    unpicked = white
                }

                null -> {}
            }
        }
}

/** What makes grey what is at a [place] of this photo; null beside it. */
internal suspend fun Negative.whiteAt(place: Place): White? =
    withContext(decoding) {
        patchAround(place, own.width, own.height)?.let { whiteOf(own.pixels(it), it, own.space) }
    }

internal val Unpicked.text: Int
    @StringRes
    get() =
        when (this) {
            Unpicked.TOO_BRIGHT -> R.string.edit_white_bright
            Unpicked.TOO_DARK -> R.string.edit_white_dark
            Unpicked.TOO_COLOURFUL -> R.string.edit_white_colourful
        }
