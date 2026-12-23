package elea.android.ui.photos.viewer

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.Saver
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.isSpecified
import androidx.compose.ui.graphics.ClipOp
import androidx.compose.ui.graphics.drawscope.clipRect
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.onClick
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.people.FaceFrames
import elea.android.ui.people.Grip
import elea.android.ui.people.PeopleEdits
import elea.android.ui.people.PersonQuestion
import elea.android.ui.people.at
import elea.android.ui.people.gripAt
import elea.android.ui.people.on
import elea.android.ui.photos.Labels
import elea.android.ui.theme.EleaTheme
import elea.core.Area
import elea.store.Asset
import elea.store.FaceChange
import elea.store.Library
import kotlin.math.roundToInt

/** The shortest side of a frame on the screen, so that its corners can still be told apart. */
private val Least = 24.dp

/** How wide the bar is at most where there is more room beside a frame than below it. */
private val SideBar = 280.dp

/** From how far a finger takes hold of a corner. */
private val Reach = 28.dp

/** How large a head usually is on the screen, higher than wide. */
private val Head = DpSize(88.dp, 110.dp)

/** How far one action of a screen reader moves a frame or its sides. */
private val Step = 16.dp

/** Has the user do what the viewer's [ViewerState.framing] is about on the photo of [asset]. */
@Composable
internal fun Framer(
    state: ViewerState,
    framing: Framing,
    asset: Asset,
    library: Library,
    edits: PeopleEdits,
    labels: Labels,
) {
    val faces by remember(library, asset.key) { library.faces(asset.key) }.collectAsStateWithLifecycle(null)
    val there = faces ?: return
    val start = framing.face?.let { face -> there.firstOrNull { it.face.key == face }?.place }
    // Somebody took it away meanwhile.
    if (framing.face != null && start == null) return LaunchedEffect(framing) { state.endFraming() }
    val resources = LocalResources.current
    // In another picture, such as that of somebody else's edit, the face is elsewhere.
    key(asset.rendering) {
        FaceEditor(
            state,
            start,
            others = there.filter { it.face.key != framing.face }.mapNotNull { it.place },
            labels,
            onCancel = state::endFraming,
        ) { place ->
            val face = framing.face
            if (face == null) {
                edits.ask(PersonQuestion.Framed(asset.key, place, asset.rendering, asset.isShared))
            } else {
                val done = resources.getString(R.string.face_frame_moved)
                edits.change(FaceChange.Move(face, place, asset.rendering), done, onDone = state::endFraming)
            }
        }
    }
}

private val AreaSaver =
    Saver<Area?, DoubleArray>(
        save = { it?.run { doubleArrayOf(left, top, width, height) } },
        restore = { (left, top, width, height) -> Area(left, top, width, height) },
    )

/** Puts a frame around a face, or changes the one that [start]s there; the [others] in the photo show faintly. */
@Composable
private fun FaceEditor(
    state: ViewerState,
    start: Area?,
    others: List<Area>,
    labels: Labels,
    onCancel: () -> Unit,
    onSubmit: (Area) -> Unit,
) {
    var place by rememberSaveable(stateSaver = AreaSaver) { mutableStateOf(start) }
    var barHeight by remember { mutableIntStateOf(0) }
    BackHandler(onBack = onCancel)
    Box(Modifier.fillMaxSize()) {
        FaceStage(state, place, others, labels) { place = it }
        val corner by remember(state) {
            derivedStateOf { clearCorner(place?.on(state.place()), state.room, barHeight) }
        }
        Surface(
            Modifier
                .align(corner)
                .onSizeChanged { barHeight = it.height }
                .safeDrawingPadding()
                .padding(12.dp)
                .widthIn(max = if (state.room.isWide) SideBar else 480.dp),
            shape = MaterialTheme.shapes.extraLarge,
            color = MaterialTheme.colorScheme.surfaceContainer,
            shadowElevation = 6.dp,
        ) {
            Column(Modifier.padding(start = 20.dp, top = 16.dp, end = 12.dp, bottom = 8.dp)) {
                Text(
                    stringResource(if (place == null) R.string.face_editor_add else R.string.face_editor_adjust),
                    Modifier.semantics { liveRegion = LiveRegionMode.Polite },
                    style = MaterialTheme.typography.bodyLarge,
                )
                FlowRow(Modifier.align(Alignment.End), Arrangement.spacedBy(8.dp, Alignment.End)) {
                    TextButton(onCancel) { Text(stringResource(R.string.cancel)) }
                    Button({ place?.let(onSubmit) }, enabled = place != null && place != start) {
                        Text(stringResource(if (start == null) R.string.face_editor_continue else R.string.person_save))
                    }
                }
            }
        }
    }
}

private val Size.isWide: Boolean get() = width > height

/** Where in a [room] a bar this high leaves the [frame] free: at the foot, else at the top, or beside it. */
internal fun clearCorner(
    frame: Rect?,
    room: Size,
    height: Int,
): Alignment =
    when {
        room.isWide -> {
            if (frame != null &&
                frame.center.x > room.width / 2
            ) {
                Alignment.BottomStart
            } else {
                Alignment.BottomEnd
            }
        }

        frame != null && frame.bottom > room.height - height && frame.top > height -> {
            Alignment.TopCenter
        }

        else -> {
            Alignment.BottomCenter
        }
    }

/** The photo's surface, on which fingers put a frame, move it or its corners, and with two of them move the photo. */
@Composable
private fun FaceStage(
    state: ViewerState,
    place: Area?,
    others: List<Area>,
    labels: Labels,
    onPlace: (Area?) -> Unit,
) {
    val colours = EleaTheme.colors
    val scrim = MaterialTheme.colorScheme.scrim
    val label = stringResource(R.string.face_editor)
    val middle = stringResource(R.string.face_editor_middle)
    val percent = { part: Double -> labels.number((part * 100).roundToInt()) }
    val told =
        place?.run {
            stringResource(R.string.face_editor_place, percent(left), percent(top), percent(width), percent(height))
        }
    val steps =
        listOf(R.string.move_left to Offset(-1f, 0f), R.string.move_right to Offset(1f, 0f)) +
            listOf(R.string.move_up to Offset(0f, -1f), R.string.move_down to Offset(0f, 1f))
    val moves = steps.map { (text, way) -> stringResource(text) to way }
    val sizes =
        listOf(R.string.make_larger to 1, R.string.make_smaller to -1).map { (text, by) -> stringResource(text) to by }
    val latest by rememberUpdatedState(place)
    val put by rememberUpdatedState(onPlace)
    val density = LocalDensity.current
    Canvas(
        Modifier
            .fillMaxSize()
            .semantics {
                contentDescription = label
                if (told != null) stateDescription = told
                liveRegion = LiveRegionMode.Polite
                if (place == null) {
                    onClick(middle) {
                        put(density.framesOn(state.place()).around(Offset(state.room.width / 2, state.room.height / 2)))
                        true
                    }
                } else {
                    val frames = density.framesOn(state.place())
                    val step = with(density) { Step.toPx() }
                    customActions =
                        moves.map { (text, way) ->
                            CustomAccessibilityAction(text) {
                                put(frames.dragged(place, Grip.Whole, way * step))
                                true
                            }
                        } +
                        sizes.map { (text, by) ->
                            CustomAccessibilityAction(text) {
                                put(frames.grown(place, by * step))
                                true
                            }
                        }
                }
            }.pointerInput(state) { detectFraming(state, { latest }) { put(it) } },
    ) {
        val photo = state.place()
        val frame = place?.on(photo)
        if (frame == null) {
            drawRect(scrim, alpha = 0.3f)
        } else {
            clipRect(frame.left, frame.top, frame.right, frame.bottom, ClipOp.Difference) {
                drawRect(scrim, alpha = 0.5f)
            }
        }
        others.forEach { drawFrame(it.on(photo), colours.mark, colours.markEdge, isDashed = true) }
        if (frame == null) return@Canvas
        drawFrame(frame, colours.mark, colours.markEdge, isDashed = false, width = 2.dp)
        for (end in listOf(false, true)) {
            for (foot in listOf(false, true)) {
                val corner = frame.at(Grip.Corner(end, foot))
                drawCircle(colours.markEdge, 10.dp.toPx(), corner)
                drawCircle(colours.mark, 8.dp.toPx(), corner)
            }
        }
    }
}

private fun Density.framesOn(photo: Rect) = FaceFrames(photo, Least.toPx(), Head.toSize())

private suspend fun PointerInputScope.detectFraming(
    state: ViewerState,
    current: () -> Area?,
    onPlace: (Area?) -> Unit,
) = awaitEachGesture {
    val down = awaitFirstDown()
    down.consume()
    val before = current()
    val grip = before?.let { gripAt(down.position, it.on(state.place()), Reach.toPx()) }
    var moves = false
    var pinches = false
    do {
        val event = awaitPointerEvent()
        if (event.changes.count { it.pressed && it.previousPressed } >= 2) {
            // The first of two fingers meant nothing by itself.
            if (moves && !pinches) onPlace(before)
            pinches = true
            val centre = event.calculateCentroid(useCurrent = false)
            if (centre.isSpecified) state.pinch(centre, event.calculatePan(), event.calculateZoom())
        } else if (!pinches) {
            val at = event.changes.firstOrNull { it.id == down.id }?.position ?: down.position
            val distance = at - down.position
            moves = moves || distance.getDistance() > viewConfiguration.touchSlop
            if (moves) {
                val frames = framesOn(state.place())
                when {
                    before == null -> onPlace(frames.between(down.position, at))

                    grip != null -> onPlace(frames.dragged(before, grip, distance))

                    // A finger that missed a corner must not draw another frame.
                    else -> state.pinch(at, event.calculatePan(), factor = 1f)
                }
            }
        }
        event.changes.forEach { it.consume() }
    } while (event.changes.any { it.pressed })
    if (!moves && !pinches && grip == null) onPlace(framesOn(state.place()).around(down.position))
}
