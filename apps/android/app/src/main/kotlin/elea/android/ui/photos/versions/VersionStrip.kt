package elea.android.ui.photos.versions

import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.toggleableState
import androidx.compose.ui.state.ToggleableState
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.floatingGlass
import elea.android.ui.photos.Labels
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.edit.EDITS
import elea.android.ui.photos.edit.PhotoEdits
import elea.android.ui.photos.edit.StageTiles
import elea.android.ui.photos.edit.subjectsOf
import elea.android.ui.photos.edit.toBitmap
import elea.android.ui.photos.edit.toPixels
import elea.android.ui.photos.edit.unlessRefused
import elea.android.ui.photos.uneditedOf
import elea.android.ui.photos.versions.ShownState.Place
import elea.engine.Stage
import elea.store.Asset
import elea.store.Library
import kotlinx.coroutines.Dispatchers

private val TILE = 64.dp

/** How wide a tile is with its name, of which two lines have to say enough; it grows with the text. */
private val COLUMN = 80.dp

/** As Material shows what cannot be used. */
private const val DISABLED = 0.38f

/**
 * What the photo can show, as small pictures to look at one after the other, and what can be done with them; [look] is
 * what shows of it in place of the photo.
 */
@Composable
internal fun VersionStrip(
    asset: Asset,
    states: List<ShownState>,
    look: VersionLook,
    library: Library,
    edits: PhotoEdits,
    labels: Labels,
    isShared: Boolean,
    onClose: () -> Unit,
) {
    val tiles = rememberTiles(library, asset)
    val picked = look.pickedOf(states)
    val list = rememberLazyListState(states.indexOf(picked).coerceAtLeast(0))
    var keeps by rememberSaveable(asset.key) { mutableStateOf(false) }
    var renamed by rememberSaveable(asset.key) { mutableStateOf<String?>(null) }
    val original = stringResource(R.string.history_original)
    val unnamed = states.firstOrNull { it.place == Place.Now }
    // What gets the name shows while it is given one.
    val keep =
        unnamed?.let {
            {
                look.pick(it)
                keeps = true
            }
        }
    Column(Modifier.fillMaxWidth().floatingGlass(MaterialTheme.shapes.extraLarge).padding(vertical = 8.dp)) {
        Heading(
            onChoose =
                { edits.show(asset.key, picked.state, picked.name ?: original) }
                    .takeIf { !picked.isShown && picked.isKnown },
            isBusy = edits.isSaving,
            onKeep = keep,
            onClose,
        )
        LazyRow(
            Modifier.fillMaxWidth().selectableGroup(),
            list,
            PaddingValues(horizontal = 8.dp),
        ) {
            items(states, key = { it.key }) { state ->
                StateTile(
                    state,
                    isPicked = state == picked,
                    tiles,
                    onPick = { look.pick(state) },
                    actions =
                        when (val place = state.place) {
                            Place.Now -> {
                                listOfNotNull(
                                    keep?.let {
                                        TileAction(R.string.version_keep, R.drawable.lucide_bookmark_plus, it)
                                    },
                                )
                            }

                            is Place.Named -> {
                                listOf(
                                    TileAction(R.string.version_rename, R.drawable.lucide_pencil) {
                                        renamed = place.name
                                    },
                                    TileAction(R.string.version_drop, R.drawable.lucide_bookmark_minus) {
                                        edits.drop(asset.key, place.name, state.state)
                                    },
                                )
                            }

                            Place.Original -> {
                                emptyList()
                            }
                        },
                )
            }
        }
        if (isShared) {
            Text(
                stringResource(R.string.versions_shared),
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                textAlign = TextAlign.Center,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
    if (keeps && unnamed != null) {
        KeepVersionDialog(asset.edit?.colour.orEmpty(), asset.versions, labels, onDismiss = { keeps = false }) {
            keeps = false
            edits.keep(asset.key, it)
        }
    }
    renamed?.let { old ->
        RenameVersionDialog(old, asset.versions, onDismiss = { renamed = null }) {
            renamed = null
            edits.rename(asset.key, old, it) { look.follow(old, it) }
        }
    }
}

/** The same for as long as the state is, and nothing a list cannot keep. */
internal val ShownState.key: String
    get() =
        when (place) {
            Place.Now -> "now"
            is Place.Named -> "version:${place.name}"
            Place.Original -> "original"
        }

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Heading(
    onChoose: (() -> Unit)?,
    isBusy: Boolean,
    onKeep: (() -> Unit)?,
    onClose: () -> Unit,
) {
    // Large text has the buttons go below the title.
    FlowRow(
        Modifier.fillMaxWidth().padding(start = 16.dp, end = 4.dp),
        Arrangement.SpaceBetween,
        itemVerticalAlignment = Alignment.CenterVertically,
    ) {
        Text(
            stringResource(R.string.versions),
            Modifier.padding(end = 8.dp).semantics { heading() },
            style = MaterialTheme.typography.titleSmall,
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (onChoose != null) {
                Button(onChoose, Modifier.weight(1f, fill = false).padding(end = 4.dp), enabled = !isBusy) {
                    Text(stringResource(R.string.versions_show))
                }
            }
            if (onKeep != null) {
                IconAction(R.drawable.lucide_plus, stringResource(R.string.version_keep), onClick = onKeep)
            }
            IconAction(R.drawable.lucide_x, stringResource(R.string.versions_close), onClick = onClose)
        }
    }
}

/** What can be done with a state, which holding its tile offers. */
internal class TileAction(
    val label: Int,
    val icon: Int,
    val run: () -> Unit,
)

/** A [state] of a photo to pick. If it [ticks], any number can be, and the check says so and not what shows everywhere. */
@Composable
internal fun StateTile(
    state: ShownState,
    isPicked: Boolean,
    tiles: StageTiles,
    onPick: () -> Unit,
    actions: List<TileAction> = emptyList(),
    ticks: Boolean = false,
    enabled: Boolean = true,
) {
    val colours = MaterialTheme.colorScheme
    val name =
        when (val place = state.place) {
            Place.Now -> stringResource(R.string.versions_now)
            is Place.Named -> place.name
            Place.Original -> stringResource(R.string.history_original)
        }
    val label = if (state.isShown && state.place != Place.Now) stringResource(R.string.versions_current, name) else name
    val isChecked = if (ticks) isPicked else state.isShown
    val spoken = actions.map { stringResource(it.label) to it.run }
    // Only for as long as it is in view.
    val picture by produceState<ImageBitmap?>(null, tiles, state.state) {
        value = if (state.isKnown) tiles.draw(state.stage)?.toBitmap()?.asImageBitmap() else null
    }
    var asks by remember { mutableStateOf(false) }
    Box {
        Column(
            Modifier
                .width(COLUMN * LocalDensity.current.fontScale.coerceIn(1f, 1.5f))
                .clip(MaterialTheme.shapes.medium)
                .alpha(if (enabled) 1f else DISABLED)
                .combinedClickable(
                    enabled,
                    role = if (ticks) Role.Checkbox else Role.RadioButton,
                    onLongClickLabel = stringResource(R.string.more_actions).takeIf { actions.isNotEmpty() },
                    onLongClick = { asks = true }.takeIf { actions.isNotEmpty() },
                    onClick = onPick,
                ).semantics {
                    if (ticks) toggleableState = ToggleableState(isPicked) else selected = isPicked
                    contentDescription = label
                    customActions =
                        spoken.map { (label, run) ->
                            CustomAccessibilityAction(label) {
                                run()
                                true
                            }
                        }
                }.padding(vertical = 4.dp),
            Arrangement.spacedBy(4.dp),
            Alignment.CenterHorizontally,
        ) {
            val shape = MaterialTheme.shapes.small
            Box(
                Modifier
                    .size(TILE)
                    .clip(shape)
                    .background(colours.surfaceContainerHighest),
            ) {
                picture?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
                if (isPicked) Box(Modifier.fillMaxSize().border(3.dp, colours.primary, shape))
                if (isChecked) {
                    Box(
                        Modifier
                            .align(Alignment.BottomEnd)
                            .padding(6.dp)
                            .size(20.dp)
                            .background(colours.primary, CircleShape),
                        Alignment.Center,
                    ) { EleaIcon(R.drawable.lucide_check, null, size = 14.dp, tint = colours.onPrimary) }
                }
            }
            Text(
                name,
                Modifier.padding(horizontal = 4.dp),
                color = if (isPicked) colours.onSurface else colours.onSurfaceVariant,
                textAlign = TextAlign.Center,
                overflow = TextOverflow.Ellipsis,
                maxLines = 2,
                minLines = 2,
                style = MaterialTheme.typography.labelMedium,
            )
        }
        DropdownMenu(asks, onDismissRequest = { asks = false }) {
            actions.forEach { action ->
                DropdownMenuItem(
                    text = { Text(stringResource(action.label)) },
                    onClick = {
                        asks = false
                        action.run()
                    },
                    leadingIcon = { EleaIcon(action.icon, null, size = 20.dp) },
                )
            }
        }
    }
}

private val ShownState.stage: Stage
    get() = state.run { Stage(EDITS.encodeToString(edit), colour, masks, retouch, isKnown) }

/** Draws the states of the [asset] from its photo without an edit, which is loaded once the first of them shows. */
@Composable
internal fun rememberTiles(
    library: Library,
    asset: Asset,
): StageTiles {
    val context = LocalContext.current.applicationContext
    val side = with(LocalDensity.current) { TILE.roundToPx() }
    val tiles =
        remember(library, asset.key, asset.file.id, side) {
            StageTiles(
                side,
                Dispatchers.Default.limitedParallelism(1),
                table = { unlessRefused { library.presets.table(it) } },
                findSubject = { subjectsOf(library, asset.key)(it, true) },
                photo = {
                    unlessRefused { uneditedOf(library, PhoneImages(context, library.phone), asset.key) }?.toPixels()
                },
            )
        }
    DisposableEffect(tiles) { onDispose(tiles::close) }
    return tiles
}
