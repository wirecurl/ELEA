package elea.android.ui.photos.edit

import android.graphics.Matrix
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.nativeCanvas
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import elea.core.PhotoDraft
import elea.core.PhotoEdit
import elea.engine.Colour

/** What the edit leaves of the photo in the [darkroom]. Held, it shows without the light and colour of the edit. */
@Composable
internal fun PhotoStage(
    state: EditorState,
    darkroom: Darkroom,
    grain: GrainLayer,
    modifier: Modifier = Modifier,
) {
    val vignette = remember { VignetteLayer() }
    Canvas(
        modifier
            .clipToBounds()
            .graphicsLayer { renderEffect = grain.effect(state) }
            .onSizeChanged {
                state.room = Rect(Offset.Zero, Size(it.width.toFloat(), it.height.toFloat()))
            }.pointerInput(state) {
                detectTapGestures(
                    onPress = {
                        state.compares = true
                        tryAwaitRelease()
                        state.compares = false
                    },
                )
            },
    ) {
        if (state.room.isEmpty || grain.run { drawGrained(state) }) return@Canvas
        val photo = (if (state.compares) darkroom.plain else darkroom.shown) ?: return@Canvas
        val crop = state.placement.rectOf(state.draft.crop)
        clipRect(crop.left, crop.top, crop.right, crop.bottom) {
            state.run { drawEdit(draft, colour, placement, swing, photo, vignette.takeUnless { compares }) }
        }
    }
}

/** The photo as it is without the edit, all of it. */
internal fun DrawScope.drawOriginal(
    state: EditorState,
    photo: Shown,
) {
    val whole = PhotoDraft(state.draft.size)
    drawPhoto(photo, PhotoEdit.NONE, whole, Placement.of(whole.crop, state.room), Swing())
}

/** All of the [photo], as the [draft] turns it, and over its crop the [vignette] in [colour]. */
internal fun DrawScope.drawEdit(
    draft: PhotoDraft,
    colour: Colour,
    placement: Placement,
    swing: Swing,
    photo: Shown,
    vignette: VignetteLayer?,
) {
    drawPhoto(photo, draft.edit, draft, placement, swing)
    vignette?.run { drawVignette(colour, placement.rectOf(draft.crop), swing) }
}

private fun DrawScope.drawPhoto(
    photo: Shown,
    edit: PhotoEdit,
    draft: PhotoDraft,
    placement: Placement,
    swing: Swing,
) {
    val matrix = Matrix()
    matrix.setScale(draft.size.width / photo.width.toFloat(), draft.size.height / photo.height.toFloat())
    matrix.postConcat(edit.projection(draft.size).toMatrix())
    matrix.postScale(placement.scale, placement.scale)
    matrix.postTranslate(placement.origin.x, placement.origin.y)
    val middle = placement.rectOf(draft.crop).center
    matrix.postRotate(swing.degrees, middle.x, middle.y)
    matrix.postScale(swing.scale * swing.scaleX, swing.scale, middle.x, middle.y)
    photo.drawOn(drawContext.canvas.nativeCanvas, matrix)
}
