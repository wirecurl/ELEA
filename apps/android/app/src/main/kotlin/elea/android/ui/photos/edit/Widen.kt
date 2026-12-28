package elea.android.ui.photos.edit

import android.content.Context
import androidx.compose.runtime.snapshotFlow
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.wideOf
import elea.engine.Space
import elea.store.Asset
import elea.store.Library
import kotlinx.coroutines.flow.first

/**
 * Has the photo of the [asset] in all the colours that the server draws an edit from, in place of a preview in sRGB. That
 * changes how strong colours look once they are edited, so it waits until no control [isHeld].
 */
internal suspend fun Source.Ready.widen(
    context: Context,
    library: Library,
    asset: Asset,
    isHeld: () -> Boolean,
) {
    if (negative.preview.space == Space.DISPLAY_P3) return
    val wide = Negative(wideOf(library, PhoneImages(context, library.phone), asset.key) ?: return)
    // What shows enlarged stays sharp.
    negative.closeUp?.let { shown ->
        CloseUpFile(context, library, asset, wide.preview).use { file ->
            file.read(shown.cut, size) { wide.closeUp = it }
        }
    }
    onceLetGo(isHeld) { negative = wide }
}

/** Does [work] as soon as nothing [isHeld]. */
internal suspend fun onceLetGo(
    isHeld: () -> Boolean,
    work: () -> Unit,
) {
    // It may be held again since that was told.
    do snapshotFlow(isHeld).first { !it } while (isHeld())
    work()
}
