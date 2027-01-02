package elea.android.ui.photos.edit

import android.graphics.Bitmap
import androidx.annotation.StringRes
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.Hyphens
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.constrainHeight
import androidx.compose.ui.unit.dp
import androidx.core.graphics.createBitmap
import elea.android.R
import elea.android.ui.components.EleaIcon
import elea.android.ui.components.IconAction
import elea.android.ui.components.IconSwitch
import elea.android.ui.photos.Labels
import elea.engine.Offer
import elea.engine.Pixels
import kotlinx.coroutines.launch
import java.nio.ByteBuffer
import kotlin.math.max
import kotlin.math.roundToInt

/** What tiles are drawn for, which is the widest they are shown. */
internal val TileSide = 120.dp

/** From here on text leaves the strength no room below square tiles. */
private const val LARGE = 1.5f

/** Where [LookControls] are. */
internal enum class LookSpace {
    /** Below the photo: the tiles lie side by side. */
    BELOW,

    /** Beside the photo, with little height. */
    BESIDE,

    /** Beside the photo, with room for a grid of tiles, which takes the height that is left. */
    BESIDE_HIGH,
    ;

    /** How much wider than high tiles are: lower where the strength would have no room below. */
    val ratio: Float
        @Composable
        get() = if (this == BESIDE || (this == BELOW && LocalDensity.current.fontScale > LARGE)) 4f / 3 else 1f
}

/**
 * Lays a look or preset on the photo, as strong as wanted. [onKeep] asks how to keep light and colour as a preset; it is
 * null when the photo only stands for others that get the look, too. [onTell] says something that shows on the photo only
 * a little.
 */
@Composable
internal fun LookControls(
    state: EditorState,
    looks: Looks,
    labels: Labels,
    onKeep: (() -> Unit)?,
    onTell: (Int) -> Unit,
    space: LookSpace,
    modifier: Modifier = Modifier,
    /** Null when the photo only stands for others. */
    improving: Improving? = null,
) {
    LaunchedEffect(looks) { looks.follow() }
    var opened by rememberSaveable { mutableStateOf<String?>(null) }
    val improvements = improving?.improvements?.takeIf { it.parts.isNotEmpty() }
    // The photo stays put when one goes from one part to the other.
    val whole = if (space == LookSpace.BELOW) modifier.keepingHeight() else modifier
    Column(whole, Arrangement.spacedBy(4.dp)) {
        if (improvements != null) PartChips(improving, hasActions = space == LookSpace.BESIDE)
        if (improvements == null || improvements.part == Part.PHOTO) {
            val lack = improving?.run { lack.takeUnless { Part.SKY in this.improvements.parts } }
            WholePhoto(state, looks, labels, opened, { opened = it }, onKeep, onTell, space, lack)
        } else {
            ImprovementControls(state, improving, labels, space)
        }
    }
}

/** Once it was as high as that it stays so, whatever it has in it. */
@Composable
private fun Modifier.keepingHeight(): Modifier {
    val density = LocalDensity.current
    var highest by remember(density) { mutableIntStateOf(0) }
    return layout { measurable, constraints ->
        val least = constraints.constrainHeight(max(highest, constraints.minHeight))
        val content = measurable.measure(constraints.copy(minHeight = least))
        highest = content.height
        layout(content.width, content.height) { content.place(0, 0) }
    }
}

/** What there is for all of the photo, of which the user [opened] the shelf with that key. */
@Composable
private fun ColumnScope.WholePhoto(
    state: EditorState,
    looks: Looks,
    labels: Labels,
    opened: String?,
    onOpen: (String) -> Unit,
    onKeep: (() -> Unit)?,
    onTell: (Int) -> Unit,
    space: LookSpace,
    /** What else there is to know. */
    @StringRes more: Int?,
) {
    val resources = LocalResources.current
    val shelves = remember(looks.offers, labels) { looks.offers.shelves(labels.sorting()) }
    val chosen = looks.chosen
    // That of the photo's own preset, until the user looks at another.
    val shelf =
        shelves.find { it.key == opened }
            ?: shelves.find { shelf -> chosen != null && chosen.name != null && chosen in shelf.offers }
            ?: shelves.first()
    Row(Modifier.padding(start = 12.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) {
            if (shelves.size > 1) {
                ShelfMenu(shelves, shelf) { onOpen(it.key) }
            } else {
                Text(
                    shelf.name(LocalResources.current),
                    Modifier.padding(ButtonDefaults.TextButtonContentPadding),
                    style = MaterialTheme.typography.labelLarge,
                )
            }
        }
        FitSwitch(state, looks, forMany = onKeep == null, onTell)
        if (onKeep != null) {
            IconAction(
                R.drawable.lucide_bookmark_plus,
                stringResource(R.string.preset_save_title),
                enabled = !state.isPlain,
                onClick = onKeep,
            )
        }
    }
    val offers = looks.offers.filter { it.isCorrection } + shelf.offers
    when (space) {
        LookSpace.BELOW, LookSpace.BESIDE -> Strip(state, looks, offers, space.ratio)
        LookSpace.BESIDE_HIGH -> Grid(state, looks, offers)
    }
    Strength(state, labels, isInLine = space != LookSpace.BELOW && fitsInLine())
    val hints =
        listOfNotNull(
            state.colour.style?.name?.takeIf { chosen == null && looks.offers.isNotEmpty() }?.let {
                stringResource(R.string.look_gone, it)
            },
        ) + chosen?.notes.orEmpty().told(resources, labels) +
            listOfNotNull(
                looks.later.takeIf { it > 0 }?.let {
                    pluralStringResource(R.plurals.looks_later, it, labels.number(it))
                },
                stringResource(R.string.looks_import_hint).takeIf {
                    onKeep != null && shelves.size == 1 && looks.later == 0
                },
                more?.let { stringResource(it) },
            )
    hints.forEach { Hint(it) }
}

@Composable
private fun Hint(text: String) =
    Text(
        text,
        Modifier.padding(horizontal = 24.dp),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        style = MaterialTheme.typography.bodySmall,
    )

/** Says which of the [shelves] is shown, and lets the user choose another. */
@Composable
private fun ShelfMenu(
    shelves: List<Shelf>,
    current: Shelf,
    onChoose: (Shelf) -> Unit,
) {
    val resources = LocalResources.current
    val label = stringResource(R.string.looks_collection)
    val name = current.name(resources)
    var isOpen by remember { mutableStateOf(false) }
    Box {
        TextButton(
            { isOpen = true },
            Modifier.semantics { contentDescription = "$label: $name" },
            colors = ButtonDefaults.textButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
        ) {
            Text(name, Modifier.weight(1f, fill = false), maxLines = 1, overflow = TextOverflow.Ellipsis)
            EleaIcon(
                R.drawable.lucide_chevron_down,
                null,
                Modifier.padding(start = 6.dp),
                size = 18.dp,
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        DropdownMenu(isOpen, onDismissRequest = { isOpen = false }, Modifier.selectableGroup()) {
            shelves.forEach { shelf ->
                val isCurrent = shelf.key == current.key
                DropdownMenuItem(
                    text = { Text(shelf.name(resources), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    onClick = {
                        isOpen = false
                        onChoose(shelf)
                    },
                    Modifier.semantics {
                        role = Role.RadioButton
                        selected = isCurrent
                    },
                    trailingIcon = { if (isCurrent) EleaIcon(R.drawable.lucide_check, null, size = 20.dp) },
                )
            }
        }
    }
}

/** How wide the tiles of a strip are: large names need wider ones. */
@Composable
internal fun tileWidth(): Dp = (80 * LocalDensity.current.fontScale).coerceIn(80f, TileSide.value).dp

@Composable
private fun Strip(
    state: EditorState,
    looks: Looks,
    offers: List<Offer>,
    ratio: Float = 1f,
) {
    val label = stringResource(R.string.looks)
    val list = rememberLazyListState()
    val place = offers.indexOf(looks.chosen) + 1
    // Only when others are shown: what the user taps brings itself into sight.
    LaunchedEffect(offers) { if (place > 0) list.scrollToItem(place) }
    LazyRow(
        Modifier.fillMaxWidth().selectableGroup().semantics { contentDescription = label },
        list,
        contentPadding = PaddingValues(horizontal = 12.dp),
    ) {
        item(NONE) { NoLook(state, looks, Modifier.width(tileWidth()), ratio) }
        items(offers, key = { it.id }) { Look(state, looks, it, Modifier.width(tileWidth()), ratio) }
    }
}

@Composable
private fun ColumnScope.Grid(
    state: EditorState,
    looks: Looks,
    offers: List<Offer>,
) {
    val label = stringResource(R.string.looks)
    val grid = rememberLazyGridState()
    val place = offers.indexOf(looks.chosen) + 1
    LaunchedEffect(offers) { if (place > 0) grid.scrollToItem(place) }
    LazyVerticalGrid(
        GridCells.Fixed(3),
        Modifier.weight(1f).selectableGroup().semantics { contentDescription = label },
        grid,
        PaddingValues(horizontal = 12.dp),
    ) {
        item(NONE) { NoLook(state, looks) }
        items(offers, key = { it.id }) { Look(state, looks, it) }
    }
}

/** The key of the tile without a look. */
private const val NONE = "none"

@Composable
private fun NoLook(
    state: EditorState,
    looks: Looks,
    modifier: Modifier = Modifier,
    ratio: Float = 1f,
) {
    val scope = rememberCoroutineScope()
    val isChosen = state.colour.style == null && looks.awaited == null
    Tile(stringResource(R.string.look_none), looks.plain, isChosen, modifier, ratio) {
        if (!isChosen) scope.launch { looks.lay(null) }
    }
}

@Composable
private fun Look(
    state: EditorState,
    looks: Looks,
    offer: Offer,
    modifier: Modifier = Modifier,
    ratio: Float = 1f,
) {
    val scope = rememberCoroutineScope()
    LaunchedEffect(looks, offer, looks.round) { if (looks.round > 0) looks.fit(offer) }
    val fitted = looks.fittedOf(offer)
    val isAwaited = looks.awaited == offer.id
    val sight = remember { BringIntoViewRequester() }
    val isChosen = isAwaited || (looks.awaited == null && looks.chosen == offer)
    LaunchedEffect(isChosen) { if (isChosen) sight.bringIntoView() }
    Tile(
        offer.title(LocalResources.current),
        fitted?.tile,
        isChosen,
        modifier.bringIntoViewRequester(sight),
        ratio,
        isAwaited,
        enabled = fitted == null || fitted.style != null,
    ) { if (!isChosen) scope.launch { looks.lay(offer) } }
}

/**
 * What the photo would look like, with the [name] of that below on up to [lines]. It [isAwaited] while it was chosen but is
 * not ready yet.
 */
@Composable
internal fun Tile(
    name: String,
    picture: Pixels?,
    isChosen: Boolean,
    modifier: Modifier,
    ratio: Float,
    isAwaited: Boolean = false,
    enabled: Boolean = true,
    lines: Int = 1,
    onClick: () -> Unit,
) {
    val waiting = stringResource(R.string.look_fitting, name)
    val shape = MaterialTheme.shapes.medium
    val colours = MaterialTheme.colorScheme
    Column(
        modifier
            .clip(shape)
            .selectable(isChosen, enabled, Role.RadioButton, onClick = onClick)
            .semantics { if (isAwaited) stateDescription = waiting }
            .alpha(if (enabled) 1f else 0.4f)
            .padding(vertical = 4.dp),
        Arrangement.spacedBy(4.dp),
        Alignment.CenterHorizontally,
    ) {
        Box(
            Modifier
                .padding(horizontal = 4.dp)
                .fillMaxWidth()
                .aspectRatio(ratio)
                .then(if (isChosen) Modifier.border(2.dp, colours.primary, shape).padding(4.dp) else Modifier)
                .clip(if (isChosen) MaterialTheme.shapes.small else shape)
                .background(colours.surfaceContainerHighest),
            Alignment.Center,
        ) {
            if (picture != null) {
                val image = remember(picture) { picture.toBitmap().asImageBitmap() }
                Image(image, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            }
            if (isAwaited) CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
        }
        Text(
            name,
            color = if (isChosen) colours.onSurface else colours.onSurfaceVariant,
            textAlign = TextAlign.Center,
            maxLines = lines,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.labelMedium.copy(hyphens = Hyphens.Auto),
        )
    }
}

internal fun Pixels.toBitmap(): Bitmap =
    createBitmap(width, height, hasAlpha = false).also { it.copyPixelsFromBuffer(ByteBuffer.wrap(bytes)) }

/** How strong the look is. Without one it is there as well, so that the photo stays put. */
@Composable
private fun Strength(
    state: EditorState,
    labels: Labels,
    isInLine: Boolean,
) {
    AmountSlider(
        state,
        strengthOf(state, labels),
        Modifier.padding(horizontal = 24.dp),
        isInLine,
        enabled = state.colour.style?.isMixable == true,
    )
}

@Composable
internal fun strengthOf(
    state: EditorState,
    labels: Labels,
): Dial {
    val strength = state.colour.style?.strength ?: 0.0
    return Dial(
        stringResource(R.string.look_strength),
        Amount(strength, labels.number(strength.roundToInt()), 0.0..100.0, step = 1.0, neutral = 100.0),
    ) { state.now.copy(colour = state.colour.withStrength(it)) }
}

/** Whether the look is fitted to the photo, as each is when it is chosen, or laid on with its values as they are. */
@Composable
private fun FitSwitch(
    state: EditorState,
    looks: Looks,
    forMany: Boolean,
    onTell: (Int) -> Unit,
) {
    val scope = rememberCoroutineScope()
    val style = state.colour.style
    val chosen = looks.chosen
    IconSwitch(
        R.drawable.lucide_wand_sparkles,
        stringResource(if (forMany) R.string.look_fit_each else R.string.look_fit),
        isOn = style?.isExact != true,
        // The correction is nothing but fitted, and what is gone cannot be fitted again.
        enabled = chosen?.isCorrection == false && style?.isMixable == true,
    ) { fits ->
        if (!fits) {
            state.change(state.colour.withExactStyle())
            onTell(if (forMany) R.string.look_unfitted_each else R.string.look_unfitted)
        } else if (chosen != null && style != null) {
            scope.launch {
                looks.lay(chosen, style.strength)
                if (state.colour.style?.isExact == false) {
                    onTell(if (forMany) R.string.look_fitted_each else R.string.look_fitted)
                }
            }
        }
    }
}
