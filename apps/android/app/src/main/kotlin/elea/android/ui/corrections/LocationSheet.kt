package elea.android.ui.corrections

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeContent
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.InputTransformation
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.maxLengthReject
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.retain.RetainObserver
import androidx.compose.runtime.retain.retain
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.round
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.announced
import elea.android.ui.photos.Labels
import elea.android.ui.places.MapButton
import elea.android.ui.places.MapPill
import elea.android.ui.places.MapState
import elea.android.ui.places.MapSurface
import elea.android.ui.places.Tiles
import elea.android.ui.places.coordinates
import elea.android.ui.places.tileLook
import elea.android.ui.places.worldPoint
import elea.store.Coordinates
import elea.store.Correction
import elea.store.KnownPlace
import elea.store.Library
import elea.store.Place
import elea.store.PlaceSummary
import elea.store.Scope
import elea.store.TileLook
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.flowOf
import kotlinx.coroutines.launch
import kotlin.math.sqrt

/** The tiles of the map, which outlast a rotation. */
@Stable
private class PinTiles(
    library: Library,
    look: TileLook,
) : RetainObserver {
    private val work = CoroutineScope(SupervisorJob() + Dispatchers.Main)
    val tiles = Tiles(work, library, look)

    override fun onRetained() = Unit

    override fun onEnteredComposition() = Unit

    override fun onExitedComposition() = Unit

    override fun onRetired() = work.cancel()

    override fun onUnused() = work.cancel()
}

/** Corrects where photos were taken: at a place found by its name, at a pin on the map, or nowhere. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun LocationSheet(
    question: CorrectionQuestion.Location,
    library: Library,
    edits: CorrectionEdits,
    labels: Labels,
) {
    val keys = question.keys
    val only = keys.singleOrNull()
    val metadata by rememberMetadata(library, only)
    val asset by remember(library, only) { only?.let(library::asset) ?: flowOf(null) }.collectAsStateWithLifecycle(null)
    val now = asset?.let { positionOf(it, metadata) }
    val known by remember(library) { library.places(Scope.ALL) }.collectAsStateWithLifecycle(emptyList())
    // Without the server only the place is known, which is near enough to begin with.
    val start = now ?: known.firstOrNull { it.place == asset?.place }?.let { Coordinates(it.latitude, it.longitude) }
    LaunchedEffect(question, start) { question.map.start = start?.let { worldPoint(it.latitude, it.longitude) } }
    val scope = rememberCoroutineScope()
    val pin = question.pin

    CorrectionSheet(
        stringResource(R.string.action_correct_location),
        if (only != null) {
            stringResource(R.string.correct_location_description)
        } else {
            labels.count(R.plurals.correct_location_description_many, keys.size)
        },
        edits,
        canSave = pin != null,
        onSave = { pin?.let { edits.correct(Correction.SetLocation(it.at, it.place), keys) } },
        fills = true,
    ) {
        PlaceSearch(library, known, question.name, labels) { place ->
            question.pin = Pin(place.position, place)
            scope.launch { question.map.goTo(worldPoint(place.position.latitude, place.position.longitude)) }
        }
        val look = tileLook()
        val tiles = retain(library, look) { PinTiles(library, look) }.tiles
        PinMap(question.map, tiles, pin?.at ?: now) { question.pin = Pin(it) }
        if (pin != null) {
            val before =
                asset?.let { whereabouts(it.place, now, labels) ?: noLocation(it, metadata) }
                    ?: stringResource(R.string.correct_location_mixed)
            BeforeAfter(
                listOf(Becomes(before, whereabouts(pin.place?.place, pin.at, labels).orEmpty())),
                note = stringResource(R.string.correct_location_unnamed).takeIf { pin.place == null },
            )
        }
        val corrected = metadata?.locationCorrection
        if (corrected != null) FileValue(locationInFile(corrected.original, labels))
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            if (only == null) {
                OtherButton(stringResource(R.string.correct_location_remove_many), !edits.busy) {
                    edits.correct(Correction.RemoveLocation, keys)
                }
                OtherButton(stringResource(R.string.correct_location_reset_many), !edits.busy) {
                    edits.resetLocation(keys)
                }
            } else {
                if (asset?.let { isNowhere(it, metadata) } == false) {
                    OtherButton(stringResource(R.string.correct_location_remove), !edits.busy) {
                        edits.correct(Correction.RemoveLocation, keys)
                    }
                }
                if (corrected != null) {
                    OtherButton(stringResource(R.string.correct_reset), !edits.busy) { edits.resetLocation(keys) }
                }
            }
        }
    }
}

/** A place with its coordinates, as far as they are known; null when nothing is. */
private fun whereabouts(
    place: Place?,
    at: Coordinates?,
    labels: Labels,
): String? =
    listOfNotNull(place?.let(labels::place), at?.let { labels.coordinates(it.latitude, it.longitude) })
        .joinToString(" · ")
        .ifEmpty { null }

/** As the server takes them. */
private const val LONGEST_NAME = 100

/** Finds a place by its name. */
@Composable
private fun PlaceSearch(
    library: Library,
    known: List<PlaceSummary>,
    typed: TextFieldState,
    labels: Labels,
    onChoose: (KnownPlace) -> Unit,
) {
    val name = typed.text.trim().toString()
    val answer = rememberPlacesNamed(library, name)
    val focus = LocalFocusManager.current
    Column {
        OutlinedTextField(
            typed,
            Modifier.fillMaxWidth(),
            label = { Text(stringResource(R.string.correct_location_search)) },
            leadingIcon = { EleaIcon(R.drawable.lucide_search, null) },
            inputTransformation = InputTransformation.maxLengthReject(LONGEST_NAME),
            keyboardOptions = KeyboardOptions(KeyboardCapitalization.Words, imeAction = ImeAction.Search),
            onKeyboardAction = { focus.clearFocus() },
            lineLimits = TextFieldLineLimits.SingleLine,
            shape = MaterialTheme.shapes.large,
        )
        if (name.isEmpty()) return@Column
        val found = remember(known, answer, name) { placesFound(known, answer.places.orEmpty(), name) }
        found.forEach { (place, isKnown) ->
            ListItem(
                Modifier.clip(MaterialTheme.shapes.medium).clickable(role = Role.Button) {
                    onChoose(place)
                    typed.clearText()
                    focus.clearFocus()
                },
                supportingContent =
                    if (isKnown) {
                        { Text(stringResource(R.string.correct_location_known)) }
                    } else {
                        null
                    },
                leadingContent = { EleaIcon(R.drawable.lucide_map_pin, null, size = 20.dp) },
                colors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainer),
            ) {
                Text(labels.place(place.place))
            }
        }
        val note =
            when {
                answer.problem != null -> answer.problem.text
                answer.places != null && found.isEmpty() -> R.string.correct_location_empty
                else -> null
            }
        if (note != null) {
            Text(
                stringResource(note),
                Modifier.padding(16.dp).announced(),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}

private val MapHeight = 260.dp
private val PinSize = 56.dp

/** A map with the pin [at] some place, which [onPin] moves: by a tap, by dragging it, or into the middle. */
@Composable
private fun PinMap(
    state: MapState,
    tiles: Tiles,
    at: Coordinates?,
    onPin: (Coordinates) -> Unit,
) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    val spot = { point: Offset -> onPin(state.frame.pointAt(state.view, point).coordinates()) }
    MapSurface(
        state,
        tiles,
        stringResource(R.string.correct_location_map),
        Modifier
            .fillMaxWidth()
            .height(MapHeight)
            .clip(MaterialTheme.shapes.large)
            .background(MaterialTheme.colorScheme.surfaceContainerHighest)
            // Those of the window are not at the edges of the map.
            .consumeWindowInsets(WindowInsets.safeContent),
        onTap = spot,
        corner = {
            Box(Modifier.padding(bottom = 12.dp)) {
                val label = stringResource(R.string.correct_location_centre)
                MapButton(R.drawable.lucide_crosshair, label, enabled = true) {
                    spot(Offset(state.frame.width / 2f, state.frame.height / 2f))
                }
            }
        },
    ) {
        if (at != null) DraggedPin(state, at, spot)
    }
    MapPill(tiles.problem, tiles::retry, Modifier.align(Alignment.CenterHorizontally))
}

/** The pin, whose foot stands [at] the spot; [onDrag] gets the point of the map it is dragged to. */
@Composable
private fun DraggedPin(
    state: MapState,
    at: Coordinates,
    onDrag: (Offset) -> Unit,
) {
    val label = stringResource(R.string.correct_location_pin)
    val spot = worldPoint(at.latitude, at.longitude)
    val from by rememberUpdatedState(spot)
    val drag by rememberUpdatedState(onDrag)
    Box(
        Modifier
            .offset { (state.frame.place(state.view, spot) - Offset(PinSize.toPx() / 2, PinSize.toPx())).round() }
            .size(PinSize)
            .semantics { contentDescription = label }
            .pointerInput(state) {
                var point = Offset.Zero
                detectDragGestures(onDragStart = { point = state.frame.place(state.view, from) }) { change, way ->
                    change.consume()
                    point += way
                    drag(point)
                }
            },
        Alignment.Center,
    ) {
        Surface(
            // Its square corner points down.
            Modifier.fillMaxSize(1 / sqrt(2f)).rotate(45f),
            shape = RoundedCornerShape(topStartPercent = 50, topEndPercent = 50, bottomStartPercent = 50),
            color = MaterialTheme.colorScheme.primary,
            shadowElevation = 4.dp,
        ) {}
        EleaIcon(R.drawable.lucide_image, null, size = 20.dp, tint = MaterialTheme.colorScheme.onPrimary)
    }
}
