package elea.android.ui.photos.comparison

import android.graphics.Bitmap
import androidx.activity.compose.BackHandler
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import androidx.lifecycle.flowWithLifecycle
import elea.android.R
import elea.android.ui.components.IconAction
import elea.android.ui.components.Named
import elea.android.ui.components.StarPicker
import elea.android.ui.photos.Labels
import elea.android.ui.photos.OnScrim
import elea.android.ui.photos.PhoneImages
import elea.android.ui.photos.Pill
import elea.android.ui.photos.Scrim
import elea.android.ui.photos.memoryOf
import elea.android.ui.photos.placeholder
import elea.android.ui.photos.thumbnailOf
import elea.android.ui.photos.viewer.FullSize
import elea.android.ui.photos.viewer.isLate
import elea.android.ui.photos.viewer.rememberPreview
import elea.android.ui.photos.viewer.rememberSaid
import elea.core.Comparison
import elea.store.Change
import elea.store.Compared
import elea.store.Library
import elea.store.Timeline
import kotlinx.coroutines.launch

/** Between the panes. */
private val GAP = 4.dp

/** From this width on a screen has room for more than two photos at a time, and one that lies on its side has as well. */
private val WIDE = 600.dp

private const val IN_PAIRS = 2

/** As many as are ever on the screen or beside it then. */
private const val AROUND = 3 * IN_PAIRS

/** The memory for all previews: enough for those of a phone in full, and those of twelve photos where there is much. */
private const val PREVIEW_SHARE = 16
private const val PREVIEWS = 192L shl 20

/** Large enough to stand for a preview until that is there. */
private val THUMBNAIL = 128.dp

/** What the bars at the bottom take at most. */
internal val ComparisonBarRoom = 116.dp

/** What the comparison page does to the library and the page it lies over. */
internal interface ComparisonActions {
    /** Changes the comparison, which changes nothing in the library. */
    fun change(next: (Comparison) -> Comparison)

    /** Tells that so [many] photos of the comparison are no longer there. */
    fun tellGone(many: Int)

    /** Moves the photos with these [keys] to the trash and ends the comparison. */
    fun trash(keys: LongArray)

    /** Ends the comparison as the user wanted, with all photos where they are. */
    fun finish()

    /** Closes it without anything being decided. */
    fun close()
}

/**
 * The photos of a [comparison] beside each other on the whole screen, enlarged and moved together. Taking one out only
 * makes room for the others; what becomes of those is asked at the end.
 */
@Composable
internal fun ComparisonPage(
    comparison: Comparison,
    library: Library,
    labels: Labels,
    online: Boolean,
    actions: ComparisonActions,
) {
    val compared = rememberCompared(library, comparison, actions)
    var finishes by rememberSaveable { mutableStateOf(false) }
    BackHandler(onBack = actions::close)
    val gone = remember(compared, comparison.keys) { compared?.let(comparison::goneFrom).orEmpty() }
    val shown = comparison.shown(gone)
    val out = comparison.out - gone
    if (compared != null) TellsGone(gone.count { it !in comparison.out }, shown.isEmpty(), actions)

    BoxWithConstraints(
        Modifier
            .fillMaxSize()
            .background(MaterialTheme.colorScheme.background)
            .safeDrawingPadding(),
    ) {
        val isWide = maxWidth >= WIDE || maxWidth > maxHeight
        val room = if (isWide) Comparison.MOST else IN_PAIRS
        val context = LocalContext.current
        val previews =
            remember(context, comparison.keys.size, isWide) {
                val most = minOf(memoryOf(context) / PREVIEW_SHARE, PREVIEWS)
                (most / minOf(comparison.keys.size, if (isWide) Comparison.MOST else AROUND)).toInt()
            }
        Column(Modifier.fillMaxSize()) {
            TopBar(shown.size, labels, actions::close, canFinish = compared != null) {
                if (compared == null) return@TopBar
                if (out.any { compared.timeline.originOf(it) == Origin.LIBRARY }) finishes = true else actions.finish()
            }
            if (compared == null) {
                Box(Modifier.weight(1f).fillMaxWidth(), Alignment.Center) {
                    if (isLate(true)) CircularProgressIndicator()
                }
            } else {
                Photos(
                    comparison,
                    compared.timeline,
                    gone,
                    shown,
                    room,
                    previews,
                    library,
                    labels,
                    online,
                    actions,
                )
            }
        }
    }
    // Those it asks about may go while it is open.
    if (finishes && compared != null && out.any { compared.timeline.originOf(it) == Origin.LIBRARY }) {
        FinishDialog(
            taken = out.map { compared.timeline.originOf(it) },
            isShared = out.any { compared.timeline.isShared(compared.timeline.indexOf(it)) },
            labels,
            onTrash = {
                finishes = false
                val own = out.filter { compared.timeline.originOf(it) == Origin.LIBRARY }
                actions.trash(own.toLongArray())
            },
            onLeave = {
                finishes = false
                actions.finish()
            },
            onDismiss = { finishes = false },
        )
    }
}

/** The photos as they are now; null until the phone has read them. */
@Composable
private fun rememberCompared(
    library: Library,
    comparison: Comparison,
    actions: ComparisonActions,
): Compared? {
    var compared by remember(library) { mutableStateOf<Compared?>(null) }
    val lifecycle = LocalLifecycleOwner.current.lifecycle
    LaunchedEffect(library, comparison.keys, lifecycle) {
        library.compared(comparison.keys).flowWithLifecycle(lifecycle).collect { now ->
            compared = now
            if (now.names.isNotEmpty()) actions.change { it.renamed(now.names) }
        }
    }
    return compared
}

/** Those of the comparison that [compared] shows under no key. */
private fun Comparison.goneFrom(compared: Compared): Set<Long> =
    keys.filterTo(HashSet()) { compared.timeline.indexOf(compared.names[it] ?: it) < 0 }

@Composable
private fun TellsGone(
    gone: Int,
    isEmpty: Boolean,
    actions: ComparisonActions,
) {
    var told by rememberSaveable { mutableIntStateOf(0) }
    LaunchedEffect(gone, isEmpty) {
        if (gone > told) actions.tellGone(gone - told)
        told = gone
        if (isEmpty) actions.close()
    }
}

private typealias Origin = ComparedPhoto.Origin

private fun Timeline.originOf(key: Long): Origin {
    val index = indexOf(key)
    return when {
        isOnlyInAlbum(index) -> Origin.ALBUM
        isOnlyOnPhone(index) -> Origin.PHONE
        else -> Origin.LIBRARY
    }
}

@Composable
private fun TopBar(
    count: Int,
    labels: Labels,
    onClose: () -> Unit,
    canFinish: Boolean,
    onFinish: () -> Unit,
) = Row(
    Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 4.dp, end = 12.dp),
    Arrangement.spacedBy(4.dp),
    Alignment.CenterVertically,
) {
    IconAction(R.drawable.lucide_x, stringResource(R.string.viewer_close), onClick = onClose)
    Text(
        labels.count(R.plurals.comparison_title, count),
        Modifier.weight(1f).semantics {
            heading()
            liveRegion = LiveRegionMode.Polite
        },
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
        style = MaterialTheme.typography.titleMedium,
    )
    Button(onFinish, enabled = canFinish) { Text(stringResource(R.string.comparison_keep)) }
}

/** The photos [shown] as far as there is [room], and below them what can be done with the one in focus. */
@Composable
private fun ColumnScope.Photos(
    comparison: Comparison,
    timeline: Timeline,
    gone: Set<Long>,
    shown: List<Long>,
    room: Int,
    previews: Int,
    library: Library,
    labels: Labels,
    online: Boolean,
    actions: ComparisonActions,
) {
    val stage = rememberSaveable(saver = StageState.Saver) { StageState() }
    val scope = rememberCoroutineScope()
    val haptics = LocalHapticFeedback.current
    val focused = comparison.focused(shown)
    val onScreen = comparison.onScreen(shown, room)
    val first = comparison.firstOf(shown, room)
    val touches =
        object : StageActions {
            override val takeOut =
                { key: Long -> actions.change { it.without(shown, key) } }.takeIf { shown.size > 1 }

            override fun focus(key: Long) = actions.change { it.focusOn(shown, key, room) }

            override fun canTurn(by: Int) = if (by > 0) first + room < shown.size else first > 0

            override fun turn(by: Int) {
                haptics.performHapticFeedback(HapticFeedbackType.SegmentTick)
                scope.launch {
                    stage.turn(StageState.Leaving(-by, onScreen)) {
                        actions.change { it.turned(shown, by, room) }
                    }
                }
            }
        }

    fun turned(by: Int) =
        if (touches.canTurn(by)) comparison.turned(shown, by, room).onScreen(shown, room) else emptyList()
    val beside =
        listOf(-1, 1).associateWith { side -> stage.leaving?.takeIf { it.side == side }?.keys ?: turned(side) }
    val photos = HashMap<Long, ComparedPhoto>()
    for (key in (onScreen + beside.values.flatten()).distinct()) {
        val index = timeline.indexOf(key)
        if (index < 0) continue
        key(key) { photos[key] = rememberPhoto(comparison, timeline, index, library, previews, online) }
    }

    var note by remember(focused) { mutableStateOf<FullSize.Note?>(null) }
    BoxWithConstraints(Modifier.weight(1f).fillMaxWidth().padding(horizontal = GAP)) {
        val gap = with(LocalDensity.current) { GAP.roundToPx() }
        SideEffect { stage.width = constraints.maxWidth + gap.toFloat() }

        fun panesOf(keys: List<Long>): List<Pane> {
            val there = keys.mapNotNull(photos::get)
            return there.zip(panesIn(constraints.maxWidth, constraints.maxHeight, there.map { it.ratio }, gap), ::Pane)
        }
        val most = pixelsEach(memoryOf(LocalContext.current), onScreen.size)
        ComparisonStage(
            stage,
            panesOf(onScreen),
            beside.mapValues { (_, keys) -> panesOf(keys) },
            focused,
            labels,
            touches,
        ) {
            val (key, version, preview) = it.photo.run { Triple(key, version, preview) }
            val detail by rememberDetail(library, key, version, preview, it.frame, stage, most, online)
            if (key == focused) LaunchedEffect(detail.note) { note = detail.note }
            detail
        }
        val said = rememberSaid(note)
        Pill(
            said?.let { stringResource(it.text) },
            Modifier.align(Alignment.BottomCenter).padding(12.dp),
            fails = said != null && said != FullSize.Note.LOADING,
        )
    }
    val out = comparison.out - gone
    val takenOut: @Composable (Modifier) -> Unit = { modifier ->
        TakenOut(out, comparison, timeline, library, labels, modifier) { key ->
            actions.change { it.with(key, gone, room) }
        }
    }
    val isWide = room > IN_PAIRS
    if (out.isNotEmpty() && !isWide) takenOut(Modifier.fillMaxWidth())
    Row(
        Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Row(Modifier.weight(1f, fill = !isWide), verticalAlignment = Alignment.CenterVertically) {
            photos[focused]?.let { Marks(it, library, labels) }
        }
        if (isWide && out.isNotEmpty()) {
            takenOut(Modifier.weight(1f))
        } else if (isWide) {
            Spacer(Modifier.weight(1f))
        }
        if (touches.canTurn(-1) || touches.canTurn(1)) Turns(first, onScreen.size, shown.size, labels, touches)
    }
}

@Composable
private fun rememberPhoto(
    comparison: Comparison,
    timeline: Timeline,
    index: Int,
    library: Library,
    most: Int,
    online: Boolean,
): ComparedPhoto {
    val key = timeline.key(index)
    val picture by rememberPreview(library, key, timeline.version(index), online, most)
    val asset by remember(library, key) { library.asset(key) }.collectAsStateWithLifecycle(null)
    val small = rememberThumbnail(library, key, timeline.version(index))
    return ComparedPhoto(
        key,
        number = comparison.keys.indexOf(key) + 1,
        origin = timeline.originOf(key),
        ratio = timeline.ratio(index),
        version = timeline.version(index),
        takenAt = timeline.takenAt(index),
        isFavourite = timeline.isFavourite(index),
        labels = asset?.labels,
        image = picture.image ?: small ?: rememberStand(timeline, index),
        preview = picture.image?.takeIf { picture.isPreview },
        isSmall = picture.isSmall || (picture.isMissing && small != null),
        isMissing = picture.isMissing && small == null,
    )
}

/** What the user thinks of the [photo] in focus, or why there is no telling. */
@Composable
private fun Marks(
    photo: ComparedPhoto,
    library: Library,
    labels: Labels,
) {
    val scope = rememberCoroutineScope()
    var rates by remember(photo.key) { mutableStateOf(false) }
    Text(
        stringResource(R.string.comparison_photo, labels.number(photo.number)),
        Modifier.padding(start = 12.dp, end = 4.dp),
        maxLines = 1,
        style = MaterialTheme.typography.titleSmall,
    )
    if (photo.origin != Origin.LIBRARY) {
        val isOnPhone = photo.origin == Origin.PHONE
        Text(
            stringResource(if (isOnPhone) R.string.comparison_only_on_phone else R.string.comparison_only_in_album),
            Modifier.padding(4.dp),
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            style = MaterialTheme.typography.bodySmall,
        )
        return
    }
    val favours = if (photo.isFavourite) Change.UNFAVOURITE else Change.FAVOURITE
    IconAction(
        if (photo.isFavourite) R.drawable.lucide_heart_filled else R.drawable.lucide_heart,
        stringResource(if (photo.isFavourite) R.string.action_unfavourite else R.string.action_favourite),
    ) { scope.launch { library.change(favours, longArrayOf(photo.key)) } }
    // A server that has never told any knows none.
    val stars = photo.labels ?: return
    Box {
        IconAction(
            if (stars.stars == null) R.drawable.lucide_star else R.drawable.lucide_star_filled,
            stringResource(R.string.comparison_rate),
        ) { rates = true }
        DropdownMenu(rates, onDismissRequest = { rates = false }) {
            Box(Modifier.padding(horizontal = 8.dp)) {
                StarPicker(stars.stars, labels) {
                    rates = false
                    scope.launch { library.rate(photo.key, it) }
                }
            }
        }
    }
}

/** Which of the photos are on the screen, and the way to the next ones for who does not swipe. */
@Composable
private fun Turns(
    first: Int,
    count: Int,
    total: Int,
    labels: Labels,
    touches: StageActions,
) = Row(verticalAlignment = Alignment.CenterVertically) {
    IconAction(
        R.drawable.lucide_chevron_left,
        stringResource(R.string.comparison_previous),
        enabled = touches.canTurn(-1),
    ) { touches.turn(-1) }
    val (from, to) = labels.number(first + 1) to labels.number(first + count)
    Text(
        stringResource(R.string.comparison_position, from, to, labels.number(total)),
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        maxLines = 1,
        style = MaterialTheme.typography.bodyMedium.copy(fontFeatureSettings = "tnum"),
    )
    IconAction(
        R.drawable.lucide_chevron_right,
        stringResource(R.string.comparison_next),
        enabled = touches.canTurn(1),
    ) { touches.turn(1) }
}

/** The photos taken [out], of which a tap brings one back. */
@Composable
private fun TakenOut(
    out: List<Long>,
    comparison: Comparison,
    timeline: Timeline,
    library: Library,
    labels: Labels,
    modifier: Modifier = Modifier,
    onBringBack: (Long) -> Unit,
) {
    val name = labels.count(R.plurals.comparison_out, out.size)
    LazyRow(
        modifier.semantics { contentDescription = name },
        contentPadding = PaddingValues(horizontal = 12.dp, vertical = 2.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        items(out, { it }) { key ->
            val index = timeline.indexOf(key)
            val number = labels.number(comparison.keys.indexOf(key) + 1)
            val image = rememberThumbnail(library, key, timeline.version(index)) ?: rememberStand(timeline, index)
            Box(Modifier.animateItem()) { BringBack(number, image) { onBringBack(key) } }
        }
    }
}

@Composable
private fun BringBack(
    number: String,
    image: Bitmap?,
    onClick: () -> Unit,
) {
    val name = stringResource(R.string.comparison_bring_back, number)
    Named(name) {
        Box(
            Modifier
                .size(48.dp)
                .clip(MaterialTheme.shapes.small)
                .clickable(role = Role.Button, onClick = onClick)
                .semantics { contentDescription = name }
                .padding(2.dp)
                .clip(MaterialTheme.shapes.small)
                .background(MaterialTheme.colorScheme.surfaceContainerHighest),
        ) {
            if (image != null) {
                Image(image.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            }
            Text(
                number,
                Modifier
                    .align(Alignment.BottomEnd)
                    .clearAndSetSemantics {}
                    .padding(2.dp)
                    .background(Scrim, MaterialTheme.shapes.extraSmall)
                    .padding(horizontal = 4.dp),
                color = OnScrim,
                style = MaterialTheme.typography.labelSmall,
            )
        }
    }
}

@Composable
private fun rememberThumbnail(
    library: Library,
    key: Long,
    version: Int,
): Bitmap? {
    val context = LocalContext.current.applicationContext
    val pixels = with(LocalDensity.current) { THUMBNAIL.roundToPx() }
    val image by produceState<Bitmap?>(null, library, key, version, pixels) {
        value = thumbnailOf(library, PhoneImages(context, library.phone), key, pixels) ?: value
    }
    return image
}

/** The colours of a photo while there is no image of it. */
@Composable
private fun rememberStand(
    timeline: Timeline,
    index: Int,
): Bitmap? = remember(timeline.key(index), timeline.version(index)) { timeline.thumbhash(index)?.let(::placeholder) }
